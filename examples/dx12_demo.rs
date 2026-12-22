//! Tries the Direct3D 12 drawing without the game: a window drawn like a game draws (Direct3D 12,
//! a flip swap chain), with the hooks put in first, as the plugin does, and a list like the menu's
//! handed over each frame. Halfway through, the window changes size. Run it under Proton or on
//! Windows: `dx12_demo.exe [seconds]`; it prints how many frames were drawn on.
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    if let Err(e) = unsafe { windows_demo::run() } {
        println!("demo failed: {e}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
mod windows_demo {
    use std::time::{Duration, Instant};

    use fpv_drone::draw::{self, Command};
    use fpv_drone::dx12;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::Win32::Graphics::Dxgi::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{Interface, w};

    unsafe extern "system" fn proc_(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT { unsafe { DefWindowProcW(w, m, wp, lp) } }

    fn menu(w: f32, h: f32, t: f32) -> (Vec<Command>, Vec<u8>) {
        let mut list = Vec::new();
        let mut text = Vec::new();
        let k = (h / 1080.0).max(0.75);
        let mut put = |kind, rgba, v: [f32; 6], s: &str| {
            let at = text.len() as u32;
            text.extend_from_slice(s.as_bytes());
            list.push(Command { kind, rgba, v, text: [at, s.len() as u32] });
        };
        let (x, y, pw) = (30.0 * k, 60.0 * k, 300.0 * k);
        put(draw::RECT, 0x0d1117e6, [x, y, pw, 225.0 * k, 8.0 * k, 0.0], "");
        put(draw::TEXT, 0xffffffff, [x + 14.0 * k, y + 12.0 * k, 1.05 * k, 0.0, 0.0, 0.0], "GRAND THEFT DRONE VI");
        let rows = ["Rates preset", "Roll centre", "Roll max", "Gravity", "Power"];
        let values = ["Betaflight", "70", "670", "1.00", "7.0"];
        for (i, (r, v)) in rows.iter().zip(values).enumerate() {
            let ry = y + (42.0 + 22.0 * i as f32) * k;
            if i == 1 { put(draw::RECT, 0x2a4a6ecc, [x + 6.0 * k, ry - 5.0 * k, pw - 12.0 * k, 20.0 * k, 4.0 * k, 0.0], ""); }
            put(draw::TEXT, 0xb8c0ccff, [x + 14.0 * k, ry, 0.8 * k, 0.0, 0.0, 0.0], r);
            let vw = draw::measure(v, 0.8 * k, h).0;
            put(draw::TEXT, 0xffffffff, [x + pw - 14.0 * k - vw, ry, 0.8 * k, 0.0, 0.0, 0.0], v);
        }
        let a = t * 1.5;
        put(draw::LINE, 0xffffffff, [w / 2.0, h / 2.0, w / 2.0 + a.cos() * 150.0 * k, h / 2.0 + a.sin() * 150.0 * k, 2.0 * k, 0.0], "");
        let speed = format!("{} km/h", (t * 7.0) as u32 % 120);
        let sw = draw::measure(&speed, 1.2 * k, h).0;
        put(draw::TEXT, 0xffffffff, [(w - sw) / 2.0, h - 90.0 * k, 1.2 * k, 0.0, 0.0, 0.0], &speed);
        (list, text)
    }

    pub unsafe fn run() -> Result<(), String> {
        unsafe {
            let seconds: f32 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(10.0);
            let started = Instant::now();
            dx12::install().as_ref().map_err(|e| format!("hooks: {e}"))?;
            println!("hooks in after {} ms", started.elapsed().as_millis());

            let instance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            let class = w!("GTDVI_dx12_demo");
            RegisterClassExW(&WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(proc_), hInstance: instance.into(), lpszClassName: class, ..Default::default() });
            let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("GTDVI dx12 demo"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 1280, 720, None, None, Some(instance.into()), None)
                .map_err(|e| e.to_string())?;

            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut device).map_err(|e| e.to_string())?;
            let device = device.ok_or("no device")?;
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() }).map_err(|e| e.to_string())?;
            let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).map_err(|e| e.to_string())?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Format: DXGI_FORMAT_R8G8B8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 3, SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD, ..Default::default()
            };
            let sc: IDXGISwapChain3 = factory.CreateSwapChainForHwnd(&queue, hwnd, &desc, None, None).map_err(|e| e.to_string())?.cast().map_err(|e| e.to_string())?;
            let heap: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 3, ..Default::default() }).map_err(|e| e.to_string())?;
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) as usize;
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).map_err(|e| e.to_string())?;
            let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).map_err(|e| e.to_string())?;
            list.Close().map_err(|e| e.to_string())?;
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).map_err(|e| e.to_string())?;
            let event = CreateEventW(None, false, false, None).map_err(|e| e.to_string())?;
            let mut value = 0u64;
            let mut resized = false;

            let begin = Instant::now();
            let mut frames = 0u64;
            while begin.elapsed() < Duration::from_secs_f32(seconds) {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
                let t = begin.elapsed().as_secs_f32();
                if !resized && t > seconds / 2.0 {
                    resized = true;
                    let _ = SetWindowPos(hwnd, None, 100, 100, 1000, 600, SWP_NOZORDER);
                    sc.ResizeBuffers(0, 0, 0, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0)).map_err(|e| format!("ResizeBuffers: {e}"))?;
                    println!("resized at frame {frames}");
                }
                if let Some((w, h)) = dx12::showing() {
                    let (l, tx) = menu(w, h, t);
                    dx12::submit(l, tx, [w, h]);
                }
                // the "game": a colour that changes
                let i = sc.GetCurrentBackBufferIndex();
                let buffer: ID3D12Resource = sc.GetBuffer(i).map_err(|e| e.to_string())?;
                let rtv = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: heap.GetCPUDescriptorHandleForHeapStart().ptr + i as usize * step };
                device.CreateRenderTargetView(&buffer, None, rtv);
                allocator.Reset().map_err(|e| e.to_string())?;
                list.Reset(&allocator, None).map_err(|e| e.to_string())?;
                let barrier = |from, to| D3D12_RESOURCE_BARRIER {
                    Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                    Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                    Anonymous: D3D12_RESOURCE_BARRIER_0 { Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER { pResource: std::mem::transmute_copy(&buffer), Subresource: 0, StateBefore: from, StateAfter: to }) },
                };
                list.ResourceBarrier(&[barrier(D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_RENDER_TARGET)]);
                list.ClearRenderTargetView(rtv, &[0.15 + 0.1 * (t * 0.7).sin(), 0.25, 0.35, 1.0], None);
                list.ResourceBarrier(&[barrier(D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_PRESENT)]);
                list.Close().map_err(|e| e.to_string())?;
                queue.ExecuteCommandLists(&[Some(list.cast().map_err(|e| e.to_string())?)]);
                sc.Present(1, DXGI_PRESENT(0)).ok().map_err(|e| format!("Present: {e}"))?;
                value += 1;
                queue.Signal(&fence, value).map_err(|e| e.to_string())?;
                if fence.GetCompletedValue() < value { let _ = fence.SetEventOnCompletion(value, event); WaitForSingleObject(event, 1000); }
                frames += 1;
            }
            let size = dx12::showing().map(|(w, h)| format!("{w}x{h}")).unwrap_or_else(|| "nothing".into());
            println!("demo done: {frames} frames shown, {} drawn on, picture {size}, problem: {:?}", dx12::drawn(), dx12::take_problem());
            let _ = DestroyWindow(hwnd);
            Ok(())
        }
    }
}
