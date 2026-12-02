#![windows_subsystem = "windows"]

use std::cell::RefCell;
use windows::core::{w, Error, Result, HSTRING, PCWSTR};
use windows_numerics::Vector2;
use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::{InvalidateRect, ValidateRect};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLIENT_WIDTH: f32 = 240.0;
const CLIENT_HEIGHT: f32 = 340.0;
const PADDING: f32 = 6.0;
const GAP: f32 = 6.0;
const BACKGROUND: D2D1_COLOR_F = rgb(0xF0F1F3);
const BUTTON: D2D1_COLOR_F = rgb(0xFFFFFF);
const BUTTON_PRESSED: D2D1_COLOR_F = rgb(0xE4E6EA);
const SHADOW: D2D1_COLOR_F = rgb(0xD6D8DD);
const FOREGROUND: D2D1_COLOR_F = rgb(0x1F2433);
const REPEAT_TIMER: usize = 1;

#[derive(Clone, Copy)]
enum Key {
    Digit(u8),
    Backspace,
    Enter,
}

const KEYS: [Key; 12] = [
    Key::Digit(7),
    Key::Digit(8),
    Key::Digit(9),
    Key::Digit(4),
    Key::Digit(5),
    Key::Digit(6),
    Key::Digit(1),
    Key::Digit(2),
    Key::Digit(3),
    Key::Backspace,
    Key::Digit(0),
    Key::Enter,
];

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

struct App {
    hwnd: HWND,
    dpi: f32,
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    stroke: ID2D1StrokeStyle,
    surface: Option<(ID2D1HwndRenderTarget, ID2D1SolidColorBrush)>,
    text_format: Option<(f32, IDWriteTextFormat)>,
    pressed: Option<usize>,
    repeat_interval: u32,
}

impl App {
    fn new(hwnd: HWND) -> Result<Self> {
        let d2d: ID2D1Factory     = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let properties             = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            dashCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 10.0,
            dashStyle: D2D1_DASH_STYLE_SOLID,
            dashOffset: 0.0,
        };
        let stroke = unsafe { d2d.CreateStrokeStyle(&properties, None)? };
        let dpi    = unsafe { GetDpiForWindow(hwnd) } as f32;

        Ok(Self {
            hwnd,
            dpi,
            d2d,
            dwrite,
            stroke,
            surface: None,
            text_format: None,
            pressed: None,
            repeat_interval: 0,
        })
    }

    fn client_pixels(&self) -> Result<D2D_SIZE_U> {
        let mut rect = RECT::default();

        unsafe { GetClientRect(self.hwnd, &mut rect)? };

        Ok(D2D_SIZE_U {
            width: (rect.right - rect.left) as u32,
            height: (rect.bottom - rect.top) as u32,
        })
    }

    fn client_dips(&self) -> Result<(f32, f32)> {
        let pixels = self.client_pixels()?;
        let scale  = self.dpi / 96.0;

        Ok((pixels.width as f32 / scale, pixels.height as f32 / scale))
    }

    fn surface(&mut self) -> Result<(ID2D1HwndRenderTarget, ID2D1SolidColorBrush)> {
        if let Some(surface) = &self.surface {
            return Ok(surface.clone());
        }

        let hwnd_properties = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd: self.hwnd,
            pixelSize: self.client_pixels()?,
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        let properties      = D2D1_RENDER_TARGET_PROPERTIES {
            dpiX: self.dpi,
            dpiY: self.dpi,
            ..Default::default()
        };
        let target          = unsafe { self.d2d.CreateHwndRenderTarget(&properties, &hwnd_properties)? };
        let brush           = unsafe { target.CreateSolidColorBrush(&FOREGROUND, None)? };
        let surface         = (target, brush);

        self.surface = Some(surface.clone());
        Ok(surface)
    }

    fn text_format(&mut self, size: f32) -> Result<IDWriteTextFormat> {
        if let Some((cached, format)) = &self.text_format {
            if *cached == size {
                return Ok(format.clone());
            }
        }

        let format = unsafe { self.dwrite.CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"))? };

        unsafe {
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        }

        self.text_format = Some((size, format.clone()));
        Ok(format)
    }

    fn invalidate(&self) -> Result<()> {
        unsafe { InvalidateRect(Some(self.hwnd), None, false).ok() }
    }

    fn resize(&mut self) -> Result<()> {
        if let Some((target, _)) = &self.surface {
            unsafe { target.Resize(&self.client_pixels()?)? };
        }

        self.invalidate()
    }

    fn set_dpi(&mut self, dpi: f32) {
        self.dpi = dpi;

        if let Some((target, _)) = &self.surface {
            unsafe { target.SetDpi(dpi, dpi) };
        }
    }

    fn press(&mut self, lparam: LPARAM) -> Result<()> {
        let scale           = self.dpi / 96.0;
        let x               = (lparam.0 & 0xFFFF) as i16 as f32 / scale;
        let y               = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / scale;
        let (width, height) = self.client_dips()?;
        let hit             = (0..KEYS.len()).find(|&index| {
            let rect = button_rect(index, width, height);

            x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
        });
        let Some(index) = hit else {
            return Ok(());
        };

        let (delay, interval) = repeat_timing()?;

        self.pressed         = Some(index);
        self.repeat_interval = interval;
        send(KEYS[index])?;
        self.schedule_repeat(delay)?;
        self.invalidate()
    }

    fn repeat(&mut self) -> Result<()> {
        let Some(index) = self.pressed else {
            return Ok(());
        };

        if !primary_button_held() {
            return self.release();
        }

        send(KEYS[index])?;
        self.schedule_repeat(self.repeat_interval)
    }

    fn schedule_repeat(&self, milliseconds: u32) -> Result<()> {
        if unsafe { SetTimer(Some(self.hwnd), REPEAT_TIMER, milliseconds, None) } == 0 {
            return Err(Error::from_win32());
        }

        Ok(())
    }

    fn release(&mut self) -> Result<()> {
        if self.pressed.take().is_none() {
            return Ok(());
        }

        unsafe { KillTimer(Some(self.hwnd), REPEAT_TIMER)? };
        self.invalidate()
    }

    fn paint(&mut self) -> Result<()> {
        let (target, brush) = self.surface()?;
        let (width, height) = self.client_dips()?;
        let side            = button_rect(0, width, height);
        let side            = (side.right - side.left).min(side.bottom - side.top);
        let format          = self.text_format((side * 0.46).round().max(1.0))?;

        unsafe {
            target.BeginDraw();
            target.Clear(Some(&BACKGROUND));
        }

        for (index, key) in KEYS.iter().enumerate() {
            let rect   = button_rect(index, width, height);
            let radius = side * 0.17;
            let shadow = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    top: rect.top + 1.5,
                    bottom: rect.bottom + 1.5,
                    ..rect
                },
                radiusX: radius,
                radiusY: radius,
            };
            let face   = D2D1_ROUNDED_RECT {
                rect,
                radiusX: radius,
                radiusY: radius,
            };
            let fill   = match self.pressed == Some(index) {
                true => BUTTON_PRESSED,
                false => BUTTON,
            };

            unsafe {
                brush.SetColor(&SHADOW);
                target.FillRoundedRectangle(&shadow, &brush);
                brush.SetColor(&fill);
                target.FillRoundedRectangle(&face, &brush);
                brush.SetColor(&FOREGROUND);
            }

            let center = Vector2 {
                X: (rect.left + rect.right) / 2.0,
                Y: (rect.top + rect.bottom) / 2.0,
            };
            let unit   = side * 0.38 / 24.0;

            match key {
                Key::Digit(digit) => {
                    let text = [u16::from(b'0' + digit)];

                    unsafe { target.DrawText(&text, &format, &rect, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL) };
                }
                Key::Backspace => self.draw_backspace(&target, &brush, center, unit)?,
                Key::Enter => self.draw_enter(&target, &brush, center, unit)?,
            }
        }

        let result = unsafe { target.EndDraw(None, None) };

        match result {
            Err(error) if error.code() == D2DERR_RECREATE_TARGET => {
                self.surface = None;
                self.invalidate()
            }
            other => other,
        }
    }

    fn draw_backspace(&self, target: &ID2D1HwndRenderTarget, brush: &ID2D1SolidColorBrush, center: Vector2, unit: f32) -> Result<()> {
        let point    = icon_point(center, unit);
        let geometry = unsafe { self.d2d.CreatePathGeometry()? };
        let sink     = unsafe { geometry.Open()? };

        unsafe {
            sink.BeginFigure(point(10.0, 5.0), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLine(point(20.0, 5.0));
            sink.AddArc(&arc(point(22.0, 7.0), 2.0 * unit));
            sink.AddLine(point(22.0, 17.0));
            sink.AddArc(&arc(point(20.0, 19.0), 2.0 * unit));
            sink.AddLine(point(10.0, 19.0));
            sink.AddLine(point(2.5, 12.0));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            target.DrawGeometry(&geometry, brush, 2.0 * unit, &self.stroke);
            target.DrawLine(point(12.0, 9.0), point(18.0, 15.0), brush, 2.0 * unit, &self.stroke);
            target.DrawLine(point(18.0, 9.0), point(12.0, 15.0), brush, 2.0 * unit, &self.stroke);
        }

        Ok(())
    }

    fn draw_enter(&self, target: &ID2D1HwndRenderTarget, brush: &ID2D1SolidColorBrush, center: Vector2, unit: f32) -> Result<()> {
        let point    = icon_point(center, unit);
        let geometry = unsafe { self.d2d.CreatePathGeometry()? };
        let sink     = unsafe { geometry.Open()? };

        unsafe {
            sink.BeginFigure(point(20.0, 4.0), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLine(point(20.0, 11.0));
            sink.AddArc(&arc(point(16.0, 15.0), 4.0 * unit));
            sink.AddLine(point(4.0, 15.0));
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.BeginFigure(point(9.0, 10.0), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLine(point(4.0, 15.0));
            sink.AddLine(point(9.0, 20.0));
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            target.DrawGeometry(&geometry, brush, 2.0 * unit, &self.stroke);
        }

        Ok(())
    }
}

const fn rgb(hex: u32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xFF) as f32 / 255.0,
        g: ((hex >> 8) & 0xFF) as f32 / 255.0,
        b: (hex & 0xFF) as f32 / 255.0,
        a: 1.0,
    }
}

fn button_rect(index: usize, width: f32, height: f32) -> D2D_RECT_F {
    let button_width  = (width - PADDING * 2.0 - GAP * 2.0) / 3.0;
    let button_height = (height - PADDING * 2.0 - GAP * 3.0 - 1.5) / 4.0;
    let left          = PADDING + (index % 3) as f32 * (button_width + GAP);
    let top           = PADDING + (index / 3) as f32 * (button_height + GAP);

    D2D_RECT_F {
        left,
        top,
        right: left + button_width,
        bottom: top + button_height,
    }
}

fn icon_point(center: Vector2, unit: f32) -> impl Fn(f32, f32) -> Vector2 {
    move |x, y| Vector2 {
        X: center.X + (x - 12.0) * unit,
        Y: center.Y + (y - 12.0) * unit,
    }
}

fn arc(point: Vector2, radius: f32) -> D2D1_ARC_SEGMENT {
    D2D1_ARC_SEGMENT {
        point,
        size: D2D_SIZE_F {
            width: radius,
            height: radius,
        },
        rotationAngle: 0.0,
        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
        arcSize: D2D1_ARC_SIZE_SMALL,
    }
}

fn primary_button_held() -> bool {
    let button = match unsafe { GetSystemMetrics(SM_SWAPBUTTON) } {
        0 => VK_LBUTTON,
        _ => VK_RBUTTON,
    };
    let state = unsafe { GetAsyncKeyState(i32::from(button.0)) };

    state as u16 & 0x8000 != 0
}

fn repeat_timing() -> Result<(u32, u32)> {
    let mut delay = 0u32;
    let mut speed = 0u32;

    unsafe {
        SystemParametersInfoW(SPI_GETKEYBOARDDELAY, 0, Some(&mut delay as *mut u32 as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))?;
        SystemParametersInfoW(SPI_GETKEYBOARDSPEED, 0, Some(&mut speed as *mut u32 as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))?;
    }

    let per_second = 2.5 + speed as f32 * 27.5 / 31.0;

    Ok((250 * (delay + 1), (1000.0 / per_second).round() as u32))
}

fn send(key: Key) -> Result<()> {
    let vk     = match key {
        Key::Digit(digit) => VIRTUAL_KEY(VK_NUMPAD0.0 + u16::from(digit)),
        Key::Backspace => VK_BACK,
        Key::Enter => VK_RETURN,
    };
    let scan   = unsafe { MapVirtualKeyW(u32::from(vk.0), MAPVK_VK_TO_VSC) } as u16;
    let input  = |flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [input(KEYBD_EVENT_FLAGS(0)), input(KEYEVENTF_KEYUP)];
    let sent   = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };

    if sent as usize != inputs.len() {
        return Err(Error::from_win32());
    }

    Ok(())
}

fn with_app(action: impl FnOnce(&mut App) -> Result<()>) -> Result<()> {
    APP.with_borrow_mut(|app| app.as_mut().map(action).transpose())?;
    Ok(())
}

fn handle(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> Result<Option<LRESULT>> {
    match message {
        WM_MOUSEACTIVATE => Ok(Some(LRESULT(MA_NOACTIVATE as isize))),
        WM_ERASEBKGND => Ok(Some(LRESULT(1))),
        WM_PAINT => {
            unsafe { ValidateRect(Some(hwnd), None).ok()? };
            with_app(App::paint)?;
            Ok(Some(LRESULT(0)))
        }
        WM_SIZE => {
            with_app(App::resize)?;
            Ok(Some(LRESULT(0)))
        }
        WM_LBUTTONDOWN => {
            with_app(|app| app.press(lparam))?;
            Ok(Some(LRESULT(0)))
        }
        WM_LBUTTONUP => {
            with_app(App::release)?;
            Ok(Some(LRESULT(0)))
        }
        WM_TIMER if wparam.0 == REPEAT_TIMER => {
            with_app(App::repeat)?;
            Ok(Some(LRESULT(0)))
        }
        WM_MOVING => {
            let rect = unsafe { &*(lparam.0 as *const RECT) };

            unsafe { SetWindowPos(hwnd, None, rect.left, rect.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)? };
            Ok(Some(LRESULT(1)))
        }
        WM_DPICHANGED => {
            let dpi  = (wparam.0 & 0xFFFF) as f32;
            let rect = unsafe { *(lparam.0 as *const RECT) };

            with_app(|app| {
                app.set_dpi(dpi);
                Ok(())
            })?;
            unsafe { SetWindowPos(hwnd, None, rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top, SWP_NOZORDER | SWP_NOACTIVATE)? };
            Ok(Some(LRESULT(0)))
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            Ok(Some(LRESULT(0)))
        }
        _ => Ok(None),
    }
}

extern "system" fn window_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match handle(hwnd, message, wparam, lparam) {
        Ok(Some(result)) => result,
        Ok(None) => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
        Err(error) => fail(&error),
    }
}

fn fail(error: &Error) -> ! {
    unsafe { MessageBoxW(None, &HSTRING::from(error.to_string()), w!("Numpad"), MB_ICONERROR) };
    std::process::exit(1);
}

fn run() -> Result<()> {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)? };

    let instance = unsafe { GetModuleHandleW(None)? };
    let class    = w!("RustNumpad");
    let style    = WS_OVERLAPPEDWINDOW;
    let ex_style = WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_APPWINDOW;
    let window   = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(window_proc),
        hInstance: instance.into(),
        hIcon: unsafe { LoadIconW(Some(instance.into()), PCWSTR(1 as *const u16))? },
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
        lpszClassName: class,
        ..Default::default()
    };

    if unsafe { RegisterClassExW(&window) } == 0 {
        return Err(Error::from_win32());
    }

    let hwnd = unsafe { CreateWindowExW(ex_style, class, w!("Numpad"), style, CW_USEDEFAULT, CW_USEDEFAULT, 0, 0, None, None, Some(instance.into()), None)? };
    let app  = App::new(hwnd)?;
    let dpi  = app.dpi;
    let mut frame = RECT {
        left: 0,
        top: 0,
        right: (CLIENT_WIDTH * dpi / 96.0).round() as i32,
        bottom: (CLIENT_HEIGHT * dpi / 96.0).round() as i32,
    };

    APP.set(Some(app));

    unsafe {
        AdjustWindowRectExForDpi(&mut frame, style, false, ex_style, dpi as u32)?;
        SetWindowPos(hwnd, None, 0, 0, frame.right - frame.left, frame.bottom - frame.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE)?;
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }

    let mut message = MSG::default();

    loop {
        match unsafe { GetMessageW(&mut message, None, 0, 0) }.0 {
            -1 => return Err(Error::from_win32()),
            0 => return Ok(()),
            _ => unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            },
        }
    }
}

fn main() {
    if let Err(error) = run() {
        fail(&error);
    }
}
