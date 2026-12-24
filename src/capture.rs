//! Monitor and window capture through Windows.Graphics.Capture. Frames never leave the GPU.
use std::sync::Mutex;
use windows::core::{factory, Interface, Result};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIDevice, IDXGIFactory1};
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
const POOL_FRAMES: i32 = 3;
/// SteamVR may still be reading the previous texture while we write the next.
const RING: usize = 3;

pub fn create_device(adapter: Option<u32>) -> Result<ID3D11Device> {
    unsafe {
        let adapter: Option<IDXGIAdapter> = match adapter {
            Some(i) => {
                let f: IDXGIFactory1 = CreateDXGIFactory1()?;
                Some(f.EnumAdapters(i)?)
            }
            None => None,
        };
        let kind = if adapter.is_some() { D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_HARDWARE };
        let mut device = None;
        // A copy per frame doesn't need the driver's helper threads, and passing work to them costs more than doing it.
        let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
        D3D11CreateDevice(adapter.as_ref(), kind, HMODULE::default(), flags, None,
            D3D11_SDK_VERSION, Some(&mut device), None, None)?;
        let device: ID3D11Device = device.unwrap();
        // Windows' capture code shares this device from its own threads.
        let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        Ok(device)
    }
}

/// A small shared texture from RGBA pixels.
pub fn image(device: &ID3D11Device, width: u32, height: u32, pixel: impl Fn(f32, f32) -> [u8; 4]) -> Result<ID3D11Texture2D> {
    let at = |i: u32, n: u32| (i as f32 + 0.5) / n as f32;
    let data: Vec<[u8; 4]> = (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).map(|(x, y)| pixel(at(x, width), at(y, height))).collect();
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: D3D11_RESOURCE_MISC_SHARED.0 as u32,
    };
    let start = D3D11_SUBRESOURCE_DATA { pSysMem: data.as_ptr() as _, SysMemPitch: width * 4, SysMemSlicePitch: 0 };
    let mut t = None;
    unsafe {
        device.CreateTexture2D(&desc, Some(&start), Some(&mut t))?;
        device.GetImmediateContext()?.Flush();
    }
    Ok(t.unwrap())
}

struct Ring {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    textures: Vec<ID3D11Texture2D>,
    next: usize,
    size: (u32, u32),
    pool_size: SizeInt32,
    winrt: IDirect3DDevice,
}
// The WinRT device wrapper is free-threaded, and the D3D device has multithread protection on.
unsafe impl Send for Ring {}

impl Ring {
    fn copy(&mut self, source: &ID3D11Texture2D) -> Result<ID3D11Texture2D> {
        unsafe {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            source.GetDesc(&mut desc);
            if self.size != (desc.Width, desc.Height) {
                desc.BindFlags = D3D11_BIND_SHADER_RESOURCE.0 as u32;
                desc.MiscFlags = D3D11_RESOURCE_MISC_SHARED.0 as u32;
                desc.Usage = D3D11_USAGE_DEFAULT;
                desc.CPUAccessFlags = 0;
                self.textures.clear();
                for _ in 0..RING {
                    let mut t = None;
                    self.device.CreateTexture2D(&desc, None, Some(&mut t))?;
                    self.textures.push(t.unwrap());
                }
                self.size = (desc.Width, desc.Height);
            }
            self.next = (self.next + 1) % RING;
            let target = self.textures[self.next].clone();
            self.context.CopyResource(&target, source);
            // SteamVR reads this from another process, so the copy has to be on its way first.
            self.context.Flush();
            Ok(target)
        }
    }
}

/// What to capture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Subject {
    Monitor(HMONITOR),
    Window(HWND),
}

pub struct Capture {
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
}

impl Capture {
    /// Calls `sink(texture, composed_at)` on a Windows thread for each new frame, as soon as it exists.
    pub fn new(
        device: &ID3D11Device,
        subject: Subject,
        sink: impl Fn(&ID3D11Texture2D, i64) + Send + Sync + 'static,
    ) -> Result<Capture> {
        unsafe {
            let winrt: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)?.cast()?;
            let items = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let item: GraphicsCaptureItem = match subject {
                Subject::Monitor(m) => items.CreateForMonitor(m)?,
                Subject::Window(w) => items.CreateForWindow(w)?,
            };
            let size = item.Size()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt, FORMAT, POOL_FRAMES, size)?;
            let session = pool.CreateCaptureSession(&item)?;
            // Windows 11 24H2 and later. Without it, Windows holds capture to about 60 fps.
            // Values under 1 ms are reported to misbehave.
            if let Err(e) = session.SetMinUpdateInterval(TimeSpan { duration: 10_000 }) {
                crate::log::note(format!("Capture may be limited to 60 fps on this Windows version: {e}"));
            }
            let _ = session.SetIsBorderRequired(false);
            if matches!(subject, Subject::Window(_)) {
                // Its menus and dropdowns, which are windows too. Also 24H2 and later.
                let _ = session.SetIncludeSecondaryWindows(true);
            }

            let ring = Mutex::new(Ring {
                device: device.clone(),
                context: device.GetImmediateContext()?,
                textures: Vec::new(),
                next: 0,
                size: (0, 0),
                pool_size: size,
                winrt,
            });
            pool.FrameArrived(&TypedEventHandler::new(move |pool: windows::core::Ref<Direct3D11CaptureFramePool>, _| {
                let Some(pool) = pool.as_ref() else { return Ok(()) };
                let mut ring = ring.lock().unwrap();
                let mut latest = None;
                while let Ok(frame) = pool.TryGetNextFrame() {
                    latest = Some(frame);
                }
                let Some(frame) = latest else { return Ok(()) };
                let composed = frame.SystemRelativeTime()?.duration;
                let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
                let texture = ring.copy(&access.GetInterface::<ID3D11Texture2D>()?)?;
                let size = frame.ContentSize()?;
                let _ = frame.Close();
                sink(&texture, composed);
                if size != ring.pool_size && size.Width > 0 && size.Height > 0 {
                    pool.Recreate(&ring.winrt, FORMAT, POOL_FRAMES, size)?;
                    ring.pool_size = size;
                }
                Ok(())
            }))?;
            session.StartCapture()?;
            Ok(Capture { session, pool })
        }
    }

    /// Whether the mouse pointer is part of the picture. It is to begin with.
    pub fn show_cursor(&self, on: bool) -> Result<()> {
        self.session.SetIsCursorCaptureEnabled(on)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
