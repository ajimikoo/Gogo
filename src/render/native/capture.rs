//! Audit only. Acquire a frame from this HWND, never from the desktop.
use super::*;
use windows::{
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::System::WinRT::{Direct3D11::*, Graphics::Capture::*},
};

pub(crate) struct Recorder {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    d: ID3D11Device,
}
impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
impl Recorder {
    pub(crate) fn start(hwnd: HWND, d: &ID3D11Device) -> Result<Self> {
        // SAFETY: only capture this owned overlay window and its device.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let factory: IGraphicsCaptureItemInterop =
                windows::core::factory::<GraphicsCaptureItem, _>()?;
            let item: GraphicsCaptureItem = factory.CreateForWindow(hwnd)?;

            let dx: IDXGIDevice = d.cast()?;
            let device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dx)?.cast()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &device,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                2,
                item.Size()?,
            )?;
            let session = pool.CreateCaptureSession(&item)?;
            session.SetIsCursorCaptureEnabled(false)?;
            session.StartCapture()?;

            Ok(Recorder {
                pool,
                session,
                d: d.clone(),
            })
        }
    }
}
impl Host {
    pub(crate) fn recorder(&self) -> Result<Recorder> {
        Recorder::start(self.hwnd(), &self.device.d3d)
    }
    pub(super) fn capture(&self) -> Result<(i32, i32, Vec<u8>)> {
        let recorder = self.recorder()?;
        let start = Instant::now();
        let mut latest = None;
        while start.elapsed() < Duration::from_secs(3) {
            pump_capture();
            if let Some(frame) = recorder.next()? {
                latest = Some(frame);
            }
            if start.elapsed() > Duration::from_millis(240) && latest.is_some() {
                break;
            }
        }
        latest.ok_or_else(|| windows::core::Error::from_hresult(E_FAIL))
    }
}
pub(crate) fn pump_capture() {
    let mut msg = MSG::default();
    // SAFETY: audit-only thread owns the window, no active app borrow in TLS.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
    std::thread::sleep(Duration::from_millis(4));
}
impl Recorder {
    pub(crate) fn next(&self) -> Result<Option<(i32, i32, Vec<u8>)>> {
        let d = &self.d;
        let Ok(frame) = self.pool.TryGetNextFrame() else {
            return Ok(None);
        };
        // SAFETY: texture and device belong to the same capture session.
        // Copy each complete row before the matching Unmap.
        unsafe {
            let texture: ID3D11Texture2D = frame
                .Surface()?
                .cast::<IDirect3DDxgiInterfaceAccess>()?
                .GetInterface()?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            texture.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as _;
            let mut staging = None;
            d.CreateTexture2D(&desc, None, Some(&mut staging))?;
            let staging = staging.ok_or_else(windows::core::Error::from_thread)?;
            let context = d.GetImmediateContext()?;
            context.CopyResource(&staging, &texture);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let mut pixels = Vec::new();
            for row in 0..desc.Height {
                pixels.extend_from_slice(std::slice::from_raw_parts(
                    map.pData
                        .cast::<u8>()
                        .add(row as usize * map.RowPitch as usize),
                    desc.Width as usize * 4,
                ));
            }
            context.Unmap(&staging, 0);
            frame.Close()?;

            Ok(Some((desc.Width as _, desc.Height as _, pixels)))
        }
    }
}
