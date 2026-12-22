//! Draws the menu and the display into the game's own picture, from inside the plugin: it hooks the
//! Direct3D 12 swap chain's Present, as overlays such as ReShade do, and draws the frame's list
//! just before the picture is shown. Vodka and LARP draw with Direct3D 12 on Windows; under
//! Proton the same calls are vkd3d-proton's, so this one way works on both, with nothing to install.
//!
//! The hooks replace entries in the shared tables of functions (vtables) of the swap chain, the
//! factory that makes swap chains and the command queue, found on small objects made for that.
//! The module is pinned first, so the code they point at stays loaded.
#![allow(non_snake_case)]
use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{ManuallyDrop, offset_of};
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D::{D3D_FEATURE_LEVEL_11_0, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Memory::{PAGE_PROTECTION_FLAGS, PAGE_READWRITE, VirtualProtect};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassExW, UnregisterClassW, WINDOW_EX_STYLE, WNDCLASSEXW, WS_POPUP,
};
use windows::core::{HRESULT, IUnknown, Interface, PCSTR, s, w};

use crate::draw::Command;
use crate::render::{self, ATLAS, Atlas, Vertex};

// ---------------------------------------------------------------- what the script thread hands over

static START: LazyLock<Instant> = LazyLock::new(Instant::now);
fn now_ms() -> u64 { START.elapsed().as_millis() as u64 }

/// This frame's list, made for a picture `size` big.
struct Picture { commands: Vec<Command>, text: Vec<u8>, size: [f32; 2], at: u64 }
static PICTURE: Mutex<Option<Picture>> = Mutex::new(None);
static WIDTH: AtomicU32 = AtomicU32::new(0);
static HEIGHT: AtomicU32 = AtomicU32::new(0);
static LAST_PRESENT: AtomicU64 = AtomicU64::new(0);
static DRAWN: AtomicU64 = AtomicU64::new(0);
/// The first thing that went wrong while drawing, for the log.
static PROBLEM: Mutex<Option<String>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }
fn problem(text: String) {
    let mut p = lock(&PROBLEM);
    if p.is_none() { *p = Some(text); }
}

/// The picture's size, while the game is showing pictures through the hook.
pub fn showing() -> Option<(f32, f32)> {
    let last = LAST_PRESENT.load(Ordering::Acquire);
    let (w, h) = (WIDTH.load(Ordering::Relaxed), HEIGHT.load(Ordering::Relaxed));
    (last != 0 && now_ms().saturating_sub(last) < 1000 && w > 0 && h > 0).then_some((w as f32, h as f32))
}
/// The list to draw on the next pictures.
pub fn submit(commands: Vec<Command>, text: Vec<u8>, size: [f32; 2]) {
    *lock(&PICTURE) = Some(Picture { commands, text, size, at: now_ms() });
}
/// Frames drawn so far.
pub fn drawn() -> u64 { DRAWN.load(Ordering::Relaxed) }
/// What went wrong, once.
pub fn take_problem() -> Option<String> { lock(&PROBLEM).take() }

// ---------------------------------------------------------------- hooks

static ORIG_PRESENT: AtomicUsize = AtomicUsize::new(0);
static ORIG_PRESENT1: AtomicUsize = AtomicUsize::new(0);
static ORIG_RESIZE: AtomicUsize = AtomicUsize::new(0);
static ORIG_RESIZE1: AtomicUsize = AtomicUsize::new(0);
static ORIG_EXECUTE: AtomicUsize = AtomicUsize::new(0);
static ORIG_CREATE: AtomicUsize = AtomicUsize::new(0);
static ORIG_CREATE_HWND: AtomicUsize = AtomicUsize::new(0);

/// Puts `hook` in the object's table at `offset`, keeping what was there in `orig`.
///
/// # Safety
/// `object` is a live COM object whose table has an entry at `offset` of `hook`'s type.
unsafe fn patch(object: *mut c_void, offset: usize, hook: usize, orig: &AtomicUsize) -> Result<(), String> {
    unsafe {
        let table = *(object as *const *mut u8);
        let slot = table.add(offset) as *mut usize;
        let current = std::ptr::read_volatile(slot);
        if current == hook { return Ok(()); }
        let mut old = PAGE_PROTECTION_FLAGS(0);
        VirtualProtect(slot as *const c_void, size_of::<usize>(), PAGE_READWRITE, &mut old).map_err(|e| format!("VirtualProtect: {e}"))?;
        orig.store(current, Ordering::SeqCst);
        std::ptr::write_volatile(slot, hook);
        let _ = VirtualProtect(slot as *const c_void, size_of::<usize>(), old, &mut old);
        Ok(())
    }
}

type PresentFn = unsafe extern "system" fn(*mut c_void, u32, DXGI_PRESENT) -> HRESULT;
type Present1Fn = unsafe extern "system" fn(*mut c_void, u32, DXGI_PRESENT, *const DXGI_PRESENT_PARAMETERS) -> HRESULT;
type ResizeFn = unsafe extern "system" fn(*mut c_void, u32, u32, u32, DXGI_FORMAT, u32) -> HRESULT;
type Resize1Fn = unsafe extern "system" fn(*mut c_void, u32, u32, u32, DXGI_FORMAT, u32, *const u32, *const *mut c_void) -> HRESULT;
type ExecuteFn = unsafe extern "system" fn(*mut c_void, u32, *const *mut c_void);
type CreateFn = unsafe extern "system" fn(*mut c_void, *mut c_void, *const DXGI_SWAP_CHAIN_DESC, *mut *mut c_void) -> HRESULT;
type CreateHwndFn = unsafe extern "system" fn(
    *mut c_void, *mut c_void, HWND, *const DXGI_SWAP_CHAIN_DESC1, *const DXGI_SWAP_CHAIN_FULLSCREEN_DESC, *mut c_void, *mut *mut c_void,
) -> HRESULT;

macro_rules! orig {
    ($slot:ident as $ty:ty) => {{
        // SAFETY: set by `patch` from the same entry of the same table, before the hook was put in.
        unsafe { std::mem::transmute::<usize, $ty>($slot.load(Ordering::SeqCst)) }
    }};
}

thread_local! {
    /// Inside a Present already: Present1 may call Present, and the picture is drawn on once.
    static PRESENTING: Cell<bool> = const { Cell::new(false) };
}

/// Draws on the picture, then shows it as the game asked.
fn presenting(this: *mut c_void, flags: DXGI_PRESENT, show: impl FnOnce() -> HRESULT) -> HRESULT {
    let outer = !PRESENTING.with(|p| p.replace(true));
    if outer && flags.0 & DXGI_PRESENT_TEST.0 == 0 {
        // a panic must not cross into the game
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| draw_on(this))).is_err() {
            problem("drawing failed (a panic)".into());
        }
    }
    let r = show();
    if outer { PRESENTING.with(|p| p.set(false)); }
    r
}
unsafe extern "system" fn present(this: *mut c_void, sync: u32, flags: DXGI_PRESENT) -> HRESULT {
    // SAFETY: the game's call, passed on as it came.
    presenting(this, flags, || unsafe { orig!(ORIG_PRESENT as PresentFn)(this, sync, flags) })
}
unsafe extern "system" fn present1(this: *mut c_void, sync: u32, flags: DXGI_PRESENT, params: *const DXGI_PRESENT_PARAMETERS) -> HRESULT {
    // SAFETY: as in `present`.
    presenting(this, flags, || unsafe { orig!(ORIG_PRESENT1 as Present1Fn)(this, sync, flags, params) })
}
unsafe extern "system" fn resize(this: *mut c_void, n: u32, w: u32, h: u32, f: DXGI_FORMAT, flags: u32) -> HRESULT {
    // the swap chain cannot change while its buffers are still held
    let _ = std::panic::catch_unwind(|| let_go(Some(this as usize)));
    // SAFETY: as in `present`.
    unsafe { orig!(ORIG_RESIZE as ResizeFn)(this, n, w, h, f, flags) }
}
unsafe extern "system" fn resize1(this: *mut c_void, n: u32, w: u32, h: u32, f: DXGI_FORMAT, flags: u32, mask: *const u32, queues: *const *mut c_void) -> HRESULT {
    let _ = std::panic::catch_unwind(|| let_go(Some(this as usize)));
    // SAFETY: as in `present`.
    unsafe { orig!(ORIG_RESIZE1 as Resize1Fn)(this, n, w, h, f, flags, mask, queues) }
}
unsafe extern "system" fn execute(this: *mut c_void, n: u32, lists: *const *mut c_void) {
    let _ = std::panic::catch_unwind(|| seen_queue(this));
    // SAFETY: as in `present`.
    unsafe { orig!(ORIG_EXECUTE as ExecuteFn)(this, n, lists) }
}
unsafe extern "system" fn create(this: *mut c_void, device: *mut c_void, desc: *const DXGI_SWAP_CHAIN_DESC, out: *mut *mut c_void) -> HRESULT {
    let _ = std::panic::catch_unwind(|| let_go(None));
    // SAFETY: as in `present`.
    let r = unsafe { orig!(ORIG_CREATE as CreateFn)(this, device, desc, out) };
    // SAFETY: on success `out` holds the new swap chain.
    if r.is_ok() && !out.is_null() { let _ = std::panic::catch_unwind(|| unsafe { made(*out, device) }); }
    r
}
unsafe extern "system" fn create_hwnd(
    this: *mut c_void, device: *mut c_void, hwnd: HWND, desc: *const DXGI_SWAP_CHAIN_DESC1, full: *const DXGI_SWAP_CHAIN_FULLSCREEN_DESC,
    output: *mut c_void, out: *mut *mut c_void,
) -> HRESULT {
    let _ = std::panic::catch_unwind(|| let_go(None));
    // SAFETY: as in `present`.
    let r = unsafe { orig!(ORIG_CREATE_HWND as CreateHwndFn)(this, device, hwnd, desc, full, output, out) };
    // SAFETY: as in `create`.
    if r.is_ok() && !out.is_null() { let _ = std::panic::catch_unwind(|| unsafe { made(*out, device) }); }
    r
}

/// Each swap chain's queue, from when it was made; and the last queue for drawing that the game
/// used, for a swap chain made before the hooks were in.
static QUEUES: Mutex<Vec<(usize, ID3D12CommandQueue)>> = Mutex::new(Vec::new());
static LAST_QUEUE: AtomicUsize = AtomicUsize::new(0);
static LAST_QUEUE_HELD: Mutex<Option<ID3D12CommandQueue>> = Mutex::new(None);

/// # Safety
/// `swapchain` is a new swap chain, `device` what it was made with.
unsafe fn made(swapchain: *mut c_void, device: *mut c_void) {
    // SAFETY: both are live COM objects for the duration of the call.
    let (Some(_), Some(unknown)) = (unsafe { IUnknown::from_raw_borrowed(&swapchain) }, unsafe { IUnknown::from_raw_borrowed(&device) }) else { return };
    if let Ok(queue) = unknown.cast::<ID3D12CommandQueue>() {
        let mut q = lock(&QUEUES);
        q.retain(|(sc, _)| *sc != swapchain as usize);
        q.push((swapchain as usize, queue));
    }
}
fn seen_queue(queue: *mut c_void) {
    if queue.is_null() || LAST_QUEUE.load(Ordering::Relaxed) == queue as usize { return; }
    // SAFETY: the game's live queue, during its call.
    let Some(q) = (unsafe { ID3D12CommandQueue::from_raw_borrowed(&queue) }) else { return };
    // SAFETY: a plain query.
    if unsafe { q.GetDesc() }.Type != D3D12_COMMAND_LIST_TYPE_DIRECT { return; }
    LAST_QUEUE.store(queue as usize, Ordering::Relaxed);
    *lock(&LAST_QUEUE_HELD) = Some(q.clone());
}
fn queue_for(swapchain: usize) -> Option<ID3D12CommandQueue> {
    lock(&QUEUES).iter().find(|(sc, _)| *sc == swapchain).map(|(_, q)| q.clone()).or_else(|| lock(&LAST_QUEUE_HELD).clone())
}

// ---------------------------------------------------------------- putting the hooks in

static INSTALLED: OnceLock<Result<(), String>> = OnceLock::new();

/// How putting the hooks in went, once it is done.
pub fn installed() -> Option<&'static Result<(), String>> { INSTALLED.get() }

/// Puts the hooks in, once; not from DllMain (it makes a device and a window).
pub fn install() -> &'static Result<(), String> {
    LazyLock::force(&START);
    INSTALLED.get_or_init(|| unsafe { install_now() })
}

unsafe extern "system" fn window_proc(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT { unsafe { DefWindowProcW(w, m, wp, lp) } }

unsafe fn install_now() -> Result<(), String> {
    unsafe {
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut device).map_err(|e| format!("D3D12CreateDevice: {e}"))?;
        let device = device.ok_or("D3D12CreateDevice gave nothing")?;
        let queue: ID3D12CommandQueue = device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })
            .map_err(|e| format!("CreateCommandQueue: {e}"))?;
        let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).map_err(|e| format!("CreateDXGIFactory2: {e}"))?;

        // a hidden window, for a swap chain to find the swap chains' table
        let instance = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandle: {e}"))?;
        let class = w!("GrandTheftDroneVI_dx12_probe");
        let wc = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(window_proc), hInstance: instance.into(), lpszClassName: class, ..Default::default() };
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), class, w!(""), WS_POPUP, 0, 0, 64, 64, None, None, Some(instance.into()), None)
            .map_err(|e| format!("CreateWindowEx: {e}"))?;
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: 64, Height: 64, Format: DXGI_FORMAT_R8G8B8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2, SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD, ..Default::default()
        };
        let made = factory.CreateSwapChainForHwnd(&queue, hwnd, &desc, None, None).map_err(|e| format!("CreateSwapChainForHwnd: {e}"));
        let result = made.and_then(|sc| {
            let sc = sc.as_raw();
            patch(sc, offset_of!(IDXGISwapChain_Vtbl, Present), present as usize, &ORIG_PRESENT)?;
            patch(sc, offset_of!(IDXGISwapChain1_Vtbl, Present1), present1 as usize, &ORIG_PRESENT1)?;
            patch(sc, offset_of!(IDXGISwapChain_Vtbl, ResizeBuffers), resize as usize, &ORIG_RESIZE)?;
            patch(sc, offset_of!(IDXGISwapChain3_Vtbl, ResizeBuffers1), resize1 as usize, &ORIG_RESIZE1)?;
            patch(queue.as_raw(), offset_of!(ID3D12CommandQueue_Vtbl, ExecuteCommandLists), execute as usize, &ORIG_EXECUTE)?;
            patch(factory.as_raw(), offset_of!(IDXGIFactory_Vtbl, CreateSwapChain), create as usize, &ORIG_CREATE)?;
            patch(factory.as_raw(), offset_of!(IDXGIFactory2_Vtbl, CreateSwapChainForHwnd), create_hwnd as usize, &ORIG_CREATE_HWND)?;
            Ok(())
        });
        // the swap chain goes first, then its window
        drop(factory);
        let _ = DestroyWindow(hwnd);
        let _ = UnregisterClassW(class, Some(instance.into()));
        result
    }
}

// ---------------------------------------------------------------- drawing

/// What drawing needs for one swap chain.
struct Gpu {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    root: ID3D12RootSignature,
    pipelines: HashMap<i32, ID3D12PipelineState>,
    srv: ID3D12DescriptorHeap,
    rtv: ID3D12DescriptorHeap,
    rtv_step: usize,
    atlas_texture: ID3D12Resource,
    atlas_upload: ID3D12Resource,
    atlas_mapped: *mut u8,
    /// The atlas texture is ready for the shader (not waiting for its first copy).
    atlas_shown: bool,
    fence: ID3D12Fence,
    value: u64,
    event: HANDLE,
    buffers: Vec<ID3D12Resource>,
    frames: Vec<Frame>,
    format: DXGI_FORMAT,
    size: (u32, u32),
    atlas: Atlas,
    vertices: Vec<Vertex>,
}
// SAFETY: used under STATE's lock only; the mapped pointer belongs to `atlas_upload`.
unsafe impl Send for Gpu {}
struct Frame { allocator: ID3D12CommandAllocator, list: ID3D12GraphicsCommandList, vb: Option<(ID3D12Resource, *mut u8, usize)>, done: u64 }

/// Per swap chain: what draws on it, or why nothing can.
static STATE: Mutex<Vec<(usize, Result<Box<Gpu>, ()>)>> = Mutex::new(Vec::new());

/// Lets go of the pictures of one swap chain, or of all, after the GPU is done with them.
fn let_go(swapchain: Option<usize>) {
    for (sc, gpu) in lock(&STATE).iter_mut() {
        if swapchain.is_some_and(|s| s != *sc) { continue; }
        if let Ok(g) = gpu { g.idle(); g.buffers.clear(); g.size = (0, 0); }
    }
}

fn draw_on(this: *mut c_void) {
    // SAFETY: the game's swap chain, during its Present.
    let Some(sc) = (unsafe { IDXGISwapChain::from_raw_borrowed(&this) }) else { return };
    // SAFETY: a plain query.
    let Ok(desc) = (unsafe { sc.GetDesc() }) else { return };
    let (w, h) = (desc.BufferDesc.Width, desc.BufferDesc.Height);
    WIDTH.store(w, Ordering::Relaxed);
    HEIGHT.store(h, Ordering::Relaxed);
    LAST_PRESENT.store(now_ms().max(1), Ordering::Release);

    let picture = lock(&PICTURE);
    let Some(p) = picture.as_ref() else { return };
    if p.commands.is_empty() || now_ms().saturating_sub(p.at) > 750 || w == 0 || h == 0 { return; }

    let mut state = lock(&STATE);
    let at = match state.iter().position(|(s, _)| *s == this as usize) {
        Some(i) => i,
        None => {
            let Some(queue) = queue_for(this as usize) else { return };
            let gpu = Gpu::new(queue).map(Box::new).map_err(|e| problem(format!("could not get ready to draw: {e}")));
            state.push((this as usize, gpu));
            state.len() - 1
        }
    };
    let Ok(gpu) = &mut state[at].1 else { return };
    match gpu.draw(sc, &desc, p) {
        Ok(true) => { DRAWN.fetch_add(1, Ordering::Relaxed); }
        Ok(false) => {}
        Err(e) => {
            problem(format!("drawing failed: {e}"));
            gpu.idle();
            state[at].1 = Err(());
        }
    }
}

const SHADER: &str = r#"
cbuffer Screen : register(b0) { float2 screen; float srgb; float unused; };
Texture2D atlas : register(t0);
SamplerState nearest : register(s0);
struct In { float2 pos : POSITION; float2 uv : TEXCOORD; float4 colour : COLOR; };
struct Out { float4 pos : SV_Position; float2 uv : TEXCOORD; float4 colour : COLOR; };
Out vs(In i) {
    Out o;
    o.pos = float4(i.pos.x / screen.x * 2.0 - 1.0, 1.0 - i.pos.y / screen.y * 2.0, 0.0, 1.0);
    o.uv = i.uv;
    o.colour = i.colour;
    if (srgb > 0.5) o.colour.rgb = pow(abs(o.colour.rgb), 2.2);
    return o;
}
float4 ps(Out o) : SV_Target { return float4(o.colour.rgb, o.colour.a * atlas.Sample(nearest, o.uv).r); }
"#;

/// The two shaders, compiled once with the d3dcompiler_47.dll every Windows and Proton has.
fn shaders() -> Result<&'static (Vec<u8>, Vec<u8>), String> {
    static SHADERS: OnceLock<Result<(Vec<u8>, Vec<u8>), String>> = OnceLock::new();
    SHADERS.get_or_init(|| unsafe {
        type Compile = unsafe extern "system" fn(
            *const c_void, usize, PCSTR, *const c_void, *mut c_void, PCSTR, PCSTR, u32, u32, *mut *mut c_void, *mut *mut c_void,
        ) -> HRESULT;
        let lib = LoadLibraryW(w!("d3dcompiler_47.dll")).map_err(|e| format!("d3dcompiler_47.dll: {e}"))?;
        let f = GetProcAddress(lib, s!("D3DCompile")).ok_or("D3DCompile is missing")?;
        let compile: Compile = std::mem::transmute(f);
        let one = |entry: PCSTR, target: PCSTR| -> Result<Vec<u8>, String> {
            let (mut code, mut errors) = (std::ptr::null_mut(), std::ptr::null_mut());
            let r = compile(SHADER.as_ptr().cast(), SHADER.len(), s!("gtdvi"), std::ptr::null(), std::ptr::null_mut(), entry, target, 0, 0, &mut code, &mut errors);
            let errors = (!errors.is_null()).then(|| ID3DBlob::from_raw(errors));
            if r.is_err() || code.is_null() {
                let why = errors.map(|e| String::from_utf8_lossy(blob(&e)).into_owned()).unwrap_or_default();
                return Err(format!("compiling the shader: {r:?} {why}"));
            }
            Ok(blob(&ID3DBlob::from_raw(code)).to_vec())
        };
        Ok((one(s!("vs"), s!("vs_5_0"))?, one(s!("ps"), s!("ps_5_0"))?))
    }).as_ref().map_err(Clone::clone)
}
fn blob(b: &ID3DBlob) -> &[u8] {
    // SAFETY: the blob's own memory, as long as the blob.
    unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()) }
}

fn heap(kind: D3D12_HEAP_TYPE) -> D3D12_HEAP_PROPERTIES { D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() } }
fn buffer_desc(size: usize) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER, Width: size as u64, Height: 1, DepthOrArraySize: 1, MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR, ..Default::default()
    }
}
/// A buffer the CPU writes and the GPU reads, mapped.
fn upload_buffer(device: &ID3D12Device, size: usize) -> Result<(ID3D12Resource, *mut u8), String> {
    let mut r: Option<ID3D12Resource> = None;
    unsafe {
        device.CreateCommittedResource(&heap(D3D12_HEAP_TYPE_UPLOAD), D3D12_HEAP_FLAG_NONE, &buffer_desc(size), D3D12_RESOURCE_STATE_GENERIC_READ, None, &mut r)
            .map_err(|e| format!("an upload buffer of {size} bytes: {e}"))?;
        let r = r.ok_or("no buffer")?;
        let mut at = std::ptr::null_mut();
        r.Map(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }), Some(&mut at)).map_err(|e| format!("Map: {e}"))?;
        Ok((r, at.cast()))
    }
}
fn transition(resource: &ID3D12Resource, from: D3D12_RESOURCE_STATES, to: D3D12_RESOURCE_STATES) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: borrowed without a reference of its own; the barrier does not outlive it
                pResource: unsafe { std::mem::transmute_copy(resource) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: from,
                StateAfter: to,
            }),
        },
    }
}
/// Pictures whose numbers are light, not as stored: the colours are made linear first.
fn linear(format: DXGI_FORMAT) -> bool {
    matches!(format, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB | DXGI_FORMAT_R16G16B16A16_FLOAT)
}

impl Gpu {
    fn new(queue: ID3D12CommandQueue) -> Result<Self, String> {
        unsafe {
            let mut device: Option<ID3D12Device> = None;
            queue.GetDevice(&mut device).map_err(|e| format!("the queue's device: {e}"))?;
            let device = device.ok_or("the queue has no device")?;
            shaders()?;
            // root: 4 numbers (the picture's size, linear or not), the atlas, a nearest sampler
            let range = D3D12_DESCRIPTOR_RANGE { RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV, NumDescriptors: 1, ..Default::default() };
            let params = [
                D3D12_ROOT_PARAMETER {
                    ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                    Anonymous: D3D12_ROOT_PARAMETER_0 { Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: 4 } },
                    ShaderVisibility: D3D12_SHADER_VISIBILITY_VERTEX,
                },
                D3D12_ROOT_PARAMETER {
                    ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                    Anonymous: D3D12_ROOT_PARAMETER_0 { DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 1, pDescriptorRanges: &range } },
                    ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
                },
            ];
            let sampler = D3D12_STATIC_SAMPLER_DESC {
                Filter: D3D12_FILTER_MIN_MAG_MIP_POINT,
                AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP, AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP, AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
                ComparisonFunc: D3D12_COMPARISON_FUNC_ALWAYS, MaxLOD: f32::MAX, ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL, ..Default::default()
            };
            let rs = D3D12_ROOT_SIGNATURE_DESC {
                NumParameters: params.len() as u32, pParameters: params.as_ptr(), NumStaticSamplers: 1, pStaticSamplers: &sampler,
                Flags: D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT,
            };
            let (mut sig, mut err) = (None, None);
            D3D12SerializeRootSignature(&rs, D3D_ROOT_SIGNATURE_VERSION_1, &mut sig, Some(&mut err))
                .map_err(|e| format!("the root signature: {e} {}", err.map(|b| String::from_utf8_lossy(blob(&b)).into_owned()).unwrap_or_default()))?;
            let root: ID3D12RootSignature = device.CreateRootSignature(0, blob(&sig.ok_or("no root signature")?)).map_err(|e| format!("CreateRootSignature: {e}"))?;

            let srv: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, NumDescriptors: 1, Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, NodeMask: 0 })
                .map_err(|e| format!("the atlas's descriptor: {e}"))?;
            let rtv: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 16, ..Default::default() })
                .map_err(|e| format!("the pictures' descriptors: {e}"))?;
            let rtv_step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) as usize;

            let tex = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D, Width: ATLAS as u64, Height: ATLAS, DepthOrArraySize: 1, MipLevels: 1,
                Format: DXGI_FORMAT_R8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, ..Default::default()
            };
            let mut atlas_texture: Option<ID3D12Resource> = None;
            device.CreateCommittedResource(&heap(D3D12_HEAP_TYPE_DEFAULT), D3D12_HEAP_FLAG_NONE, &tex, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut atlas_texture)
                .map_err(|e| format!("the atlas: {e}"))?;
            let atlas_texture = atlas_texture.ok_or("no atlas")?;
            device.CreateShaderResourceView(&atlas_texture, None, srv.GetCPUDescriptorHandleForHeapStart());
            let (atlas_upload, atlas_mapped) = upload_buffer(&device, (ATLAS * ATLAS) as usize)?;

            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).map_err(|e| format!("CreateFence: {e}"))?;
            let event = CreateEventW(None, false, false, None).map_err(|e| format!("CreateEvent: {e}"))?;
            Ok(Self {
                device, queue, root, pipelines: HashMap::new(), srv, rtv, rtv_step, atlas_texture, atlas_upload, atlas_mapped, atlas_shown: false,
                fence, value: 0, event, buffers: Vec::new(), frames: Vec::new(), format: DXGI_FORMAT_UNKNOWN, size: (0, 0),
                atlas: Atlas::default(), vertices: Vec::new(),
            })
        }
    }

    /// Waits until the GPU has done all that was given to it here.
    fn idle(&self) { self.wait(self.value); }
    fn wait(&self, value: u64) {
        unsafe {
            if self.fence.GetCompletedValue() >= value { return; }
            if self.fence.SetEventOnCompletion(value, self.event).is_ok() { WaitForSingleObject(self.event, 2000); }
        }
    }

    fn pipeline(&mut self, format: DXGI_FORMAT) -> Result<ID3D12PipelineState, String> {
        if let Some(p) = self.pipelines.get(&format.0) { return Ok(p.clone()); }
        let (vs, ps) = shaders()?;
        let inputs = [
            D3D12_INPUT_ELEMENT_DESC { SemanticName: s!("POSITION"), Format: DXGI_FORMAT_R32G32_FLOAT, AlignedByteOffset: 0, ..Default::default() },
            D3D12_INPUT_ELEMENT_DESC { SemanticName: s!("TEXCOORD"), Format: DXGI_FORMAT_R32G32_FLOAT, AlignedByteOffset: 8, ..Default::default() },
            D3D12_INPUT_ELEMENT_DESC { SemanticName: s!("COLOR"), Format: DXGI_FORMAT_R8G8B8A8_UNORM, AlignedByteOffset: 16, ..Default::default() },
        ];
        let mut blend = D3D12_BLEND_DESC::default();
        blend.RenderTarget[0] = D3D12_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(), LogicOpEnable: false.into(),
            SrcBlend: D3D12_BLEND_SRC_ALPHA, DestBlend: D3D12_BLEND_INV_SRC_ALPHA, BlendOp: D3D12_BLEND_OP_ADD,
            SrcBlendAlpha: D3D12_BLEND_ZERO, DestBlendAlpha: D3D12_BLEND_ONE, BlendOpAlpha: D3D12_BLEND_OP_ADD,
            LogicOp: D3D12_LOGIC_OP_NOOP,
            RenderTargetWriteMask: (D3D12_COLOR_WRITE_ENABLE_RED.0 | D3D12_COLOR_WRITE_ENABLE_GREEN.0 | D3D12_COLOR_WRITE_ENABLE_BLUE.0) as u8,
        };
        let mut formats = [DXGI_FORMAT_UNKNOWN; 8];
        formats[0] = format;
        let desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            // SAFETY: borrowed for the call
            pRootSignature: unsafe { std::mem::transmute_copy(&self.root) },
            VS: D3D12_SHADER_BYTECODE { pShaderBytecode: vs.as_ptr().cast(), BytecodeLength: vs.len() },
            PS: D3D12_SHADER_BYTECODE { pShaderBytecode: ps.as_ptr().cast(), BytecodeLength: ps.len() },
            BlendState: blend,
            SampleMask: u32::MAX,
            RasterizerState: D3D12_RASTERIZER_DESC { FillMode: D3D12_FILL_MODE_SOLID, CullMode: D3D12_CULL_MODE_NONE, DepthClipEnable: true.into(), ..Default::default() },
            InputLayout: D3D12_INPUT_LAYOUT_DESC { pInputElementDescs: inputs.as_ptr(), NumElements: inputs.len() as u32 },
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            NumRenderTargets: 1,
            RTVFormats: formats,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        // SAFETY: everything the description points at lives through the call.
        let p: ID3D12PipelineState = unsafe { self.device.CreateGraphicsPipelineState(&desc) }.map_err(|e| format!("the pipeline for format {}: {e}", format.0))?;
        self.pipelines.insert(format.0, p.clone());
        Ok(p)
    }

    /// Gets the swap chain's pictures again when they changed.
    fn pictures(&mut self, sc: &IDXGISwapChain, desc: &DXGI_SWAP_CHAIN_DESC) -> Result<(), String> {
        let size = (desc.BufferDesc.Width, desc.BufferDesc.Height);
        if self.buffers.len() == desc.BufferCount as usize && self.size == size && self.format == desc.BufferDesc.Format { return Ok(()); }
        self.idle();
        self.buffers.clear();
        if desc.BufferCount as usize > 16 { return Err(format!("{} pictures in the swap chain", desc.BufferCount)); }
        unsafe {
            let start = self.rtv.GetCPUDescriptorHandleForHeapStart();
            for i in 0..desc.BufferCount {
                let b: ID3D12Resource = sc.GetBuffer(i).map_err(|e| format!("picture {i}: {e}"))?;
                self.device.CreateRenderTargetView(&b, None, D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start.ptr + i as usize * self.rtv_step });
                self.buffers.push(b);
            }
            while self.frames.len() < self.buffers.len() {
                let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).map_err(|e| format!("CreateCommandAllocator: {e}"))?;
                let list: ID3D12GraphicsCommandList = self.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).map_err(|e| format!("CreateCommandList: {e}"))?;
                list.Close().map_err(|e| format!("Close: {e}"))?;
                self.frames.push(Frame { allocator, list, vb: None, done: 0 });
            }
        }
        (self.size, self.format) = (size, desc.BufferDesc.Format);
        Ok(())
    }

    /// Draws the list on the picture about to be shown. False: nothing to draw.
    fn draw(&mut self, sc: &IDXGISwapChain, desc: &DXGI_SWAP_CHAIN_DESC, p: &Picture) -> Result<bool, String> {
        let sc3: IDXGISwapChain3 = sc.cast().map_err(|e| format!("IDXGISwapChain3: {e}"))?;
        self.pictures(sc, desc)?;
        let (w, h) = self.size;
        render::build(&p.commands, &p.text, p.size, [w as f32, h as f32], &mut self.atlas, &mut self.vertices);
        if self.vertices.is_empty() { return Ok(false); }
        let pipeline = self.pipeline(self.format)?;
        // SAFETY: a plain query.
        let i = unsafe { sc3.GetCurrentBackBufferIndex() } as usize;
        if i >= self.buffers.len() { return Err(format!("picture {i} of {}", self.buffers.len())); }
        self.wait(self.frames[i].done);

        let bytes = self.vertices.len() * size_of::<Vertex>();
        if self.frames[i].vb.as_ref().is_none_or(|v| v.2 < bytes) {
            let size = bytes.next_power_of_two().max(64 * 1024);
            let (b, at) = upload_buffer(&self.device, size)?;
            self.frames[i].vb = Some((b, at, size));
        }
        let new_letters = self.atlas.dirty;
        if new_letters {
            // the atlas may be in use by frames still on the GPU
            self.idle();
            // SAFETY: the upload buffer is mapped and ATLAS² bytes, as are the pixels.
            unsafe { std::ptr::copy_nonoverlapping(self.atlas.pixels.as_ptr(), self.atlas_mapped, self.atlas.pixels.len()) };
            self.atlas.dirty = false;
        }
        let f = &self.frames[i];
        let (vb, vb_at, _) = f.vb.as_ref().expect("made above");
        // SAFETY: the buffer is mapped, big enough, and the GPU is done with it (waited above).
        unsafe { std::ptr::copy_nonoverlapping(self.vertices.as_ptr() as *const u8, *vb_at, bytes) };

        let buffer = &self.buffers[i];
        unsafe {
            f.allocator.Reset().map_err(|e| format!("allocator Reset: {e}"))?;
            f.list.Reset(&f.allocator, &pipeline).map_err(|e| format!("list Reset: {e}"))?;
            let l = &f.list;
            if new_letters {
                if self.atlas_shown { l.ResourceBarrier(&[transition(&self.atlas_texture, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COPY_DEST)]); }
                let dst = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&self.atlas_texture),
                    Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
                };
                let src = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&self.atlas_upload),
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                        PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                            Offset: 0,
                            Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: DXGI_FORMAT_R8_UNORM, Width: ATLAS, Height: ATLAS, Depth: 1, RowPitch: ATLAS },
                        },
                    },
                };
                l.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
                l.ResourceBarrier(&[transition(&self.atlas_texture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE)]);
                self.atlas_shown = true;
            }
            l.ResourceBarrier(&[transition(buffer, D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_RENDER_TARGET)]);
            let rtv = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: self.rtv.GetCPUDescriptorHandleForHeapStart().ptr + i * self.rtv_step };
            l.OMSetRenderTargets(1, Some(&rtv), false, None);
            l.RSSetViewports(&[D3D12_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: w as f32, Height: h as f32, MinDepth: 0.0, MaxDepth: 1.0 }]);
            l.RSSetScissorRects(&[RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 }]);
            l.SetGraphicsRootSignature(&self.root);
            l.SetDescriptorHeaps(&[Some(self.srv.clone())]);
            let constants = [w as f32, h as f32, if linear(self.format) { 1.0 } else { 0.0 }, 0.0];
            l.SetGraphicsRoot32BitConstants(0, 4, constants.as_ptr().cast(), 0);
            l.SetGraphicsRootDescriptorTable(1, self.srv.GetGPUDescriptorHandleForHeapStart());
            l.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            l.IASetVertexBuffers(0, Some(&[D3D12_VERTEX_BUFFER_VIEW { BufferLocation: vb.GetGPUVirtualAddress(), SizeInBytes: bytes as u32, StrideInBytes: size_of::<Vertex>() as u32 }]));
            l.DrawInstanced(self.vertices.len() as u32, 1, 0, 0);
            l.ResourceBarrier(&[transition(buffer, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_PRESENT)]);
            l.Close().map_err(|e| format!("list Close: {e}"))?;
            self.queue.ExecuteCommandLists(&[Some(l.cast().map_err(|e| format!("{e}"))?)]);
            self.value += 1;
            self.queue.Signal(&self.fence, self.value).map_err(|e| format!("Signal: {e}"))?;
        }
        self.frames[i].done = self.value;
        Ok(true)
    }
}
