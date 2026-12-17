//! Audit only. Acquire a frame from this HWND, never from the desktop.
use super::*;
use windows::{
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::System::WinRT::{Direct3D11::*, Graphics::Capture::*},
};
impl Host {
    pub(super) fn capture(&self) -> Result<(i32, i32, Vec<u8>)> {
        // SAFETY: self owns this window, graphics device and the staging resource.
        // Copy only the mapped texture's rows before unmapping it.
        unsafe {
            let hwnd = self.hwnd();
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let factory: IGraphicsCaptureItemInterop =
                windows::core::factory::<GraphicsCaptureItem, _>()?;
            let item: GraphicsCaptureItem = factory.CreateForWindow(hwnd)?;
            let d = &self.device.d3d;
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
            let start = Instant::now();
            let mut msg = MSG::default();
            let frame = loop {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
                if start.elapsed() > Duration::from_secs(3) {
                    return Err(windows::core::Error::from_hresult(E_FAIL));
                }
                std::thread::sleep(Duration::from_millis(10));
                if start.elapsed() > Duration::from_millis(240) {
                    if let Ok(frame) = pool.TryGetNextFrame() {
                        break frame;
                    }
                }
            };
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
            session.Close()?;
            pool.Close()?;
            Ok((desc.Width as _, desc.Height as _, pixels))
        }
    }
}
