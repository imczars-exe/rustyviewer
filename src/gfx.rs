//! Dibujo con Direct2D y DirectWrite sobre una cadena de intercambio de la ventana.

use crate::files::Rgb;
use std::collections::HashMap;
use std::sync::mpsc::Receiver;
use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{HSTRING, Interface, Result, w};
use windows_numerics::Matrix3x2;

pub const ICONOS: &str = "Segoe MDL2 Assets";

#[derive(Clone, Copy, PartialEq)]
pub enum Alinear {
    Izquierda,
    Centro,
    Derecha,
}

pub fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x0, top: y0, right: x1, bottom: y1 }
}

fn color(c: Rgb) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a: 1.0 }
}

fn dispositivo(tipo: D3D_DRIVER_TYPE, marcas: D3D11_CREATE_DEVICE_FLAG) -> Result<ID3D11Device> {
    let mut d3d = None;
    // SAFETY: creación estándar de Direct3D.
    unsafe { D3D11CreateDevice(None, tipo, HMODULE::default(), marcas, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None)? };
    d3d.ok_or_else(windows::core::Error::empty)
}

fn tarjeta() -> Result<ID3D11Device> {
    dispositivo(D3D_DRIVER_TYPE_HARDWARE, D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT)
}

pub const WM_GRAFICA: u32 = 0x8005;

struct Aparato(ID3D11Device);
// SAFETY: un dispositivo de Direct3D 11 se puede usar desde cualquier hilo.
unsafe impl Send for Aparato {}

pub struct Gfx {
    pub d3d: ID3D11Device,
    pub ctx: ID2D1DeviceContext,
    cadena: Option<IDXGISwapChain1>,
    ventana: HWND,
    /// Usando la tarjeta gráfica (si no, se dibuja por software).
    pub grafica: bool,
    /// Donde llega la tarjeta que arranca `preparar`.
    lista: Option<Receiver<Aparato>>,
    texto: IDWriteFactory,
    pincel: ID2D1SolidColorBrush,
    formatos: HashMap<(String, u32), IDWriteTextFormat>,
}

impl Gfx {
    /// Arrancar la tarjeta gráfica cuesta ~200 ms: una foto se empieza a dibujar por software
    /// y se pasa a ella cuando `preparar` la tiene lista. El video la pide de entrada.
    pub fn nuevo(ventana: HWND, grafica: bool) -> Result<Self> {
        let d3d = if grafica { tarjeta().ok() } else { None };
        match d3d {
            Some(d3d) => Self::con(ventana, d3d, true),
            None => Self::con(ventana, dispositivo(D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_BGRA_SUPPORT)?, false),
        }
    }

    fn con(ventana: HWND, d3d: ID3D11Device, grafica: bool) -> Result<Self> {
        // SAFETY: creación estándar de Direct2D, DirectWrite y la cadena de la ventana.
        unsafe {
            // El motor de video usa el mismo dispositivo desde sus hilos.
            let _ = d3d.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            let dxgi: IDXGIDevice = d3d.cast()?;
            // Un solo cuadro en cola: con más, el zoom va por detrás de la rueda.
            let _ = d3d.cast::<IDXGIDevice1>()?.SetMaximumFrameLatency(1);
            let fabrica: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let ctx = fabrica.CreateDevice(&dxgi)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let dxgi_fabrica: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                ..Default::default()
            };
            let cadena = dxgi_fabrica.CreateSwapChainForHwnd(&d3d, ventana, &desc, None, None)?;
            let pincel = ctx.CreateSolidColorBrush(&color([1.0; 3]), None)?;
            let texto = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let g = Self { d3d, ctx, cadena: Some(cadena), ventana, grafica, lista: None, texto, pincel, formatos: HashMap::new() };
            g.destino()?;
            Ok(g)
        }
    }

    /// Arranca la tarjeta gráfica en otro hilo mientras se decodifica la primera foto.
    /// Avisa a la ventana con `WM_GRAFICA`, y entonces toca `acelerar`.
    pub fn preparar(&mut self) {
        let (enviar, lista) = std::sync::mpsc::channel();
        let ventana = self.ventana.0 as isize;
        std::thread::spawn(move || {
            if let Ok(d3d) = tarjeta()
                && enviar.send(Aparato(d3d)).is_ok()
            {
                // SAFETY: PostMessage es seguro desde cualquier hilo.
                unsafe { _ = PostMessageW(Some(HWND(ventana as *mut _)), WM_GRAFICA, WPARAM(0), LPARAM(0)) };
            }
        });
        self.lista = Some(lista);
    }

    /// Pasa a la tarjeta gráfica. `true` si cambió: las imágenes anteriores ya no sirven.
    pub fn acelerar(&mut self) -> bool {
        if self.grafica {
            return false;
        }
        let lista = self.lista.take().and_then(|l| l.try_recv().ok()).map(|a| a.0);
        // SAFETY: la cadena anterior debe soltarse del todo antes de crear otra en la misma ventana.
        unsafe {
            self.ctx.SetTarget(None);
            self.cadena = None;
            if let Ok(c) = self.d3d.GetImmediateContext() {
                c.ClearState();
                c.Flush();
            }
        }
        let nuevo = match lista {
            Some(d3d) => Self::con(self.ventana, d3d, true),
            None => Self::nuevo(self.ventana, true),
        };
        match nuevo.or_else(|_| Self::nuevo(self.ventana, false)) {
            Ok(g) => {
                *self = g;
                true
            }
            Err(_) => false,
        }
    }

    unsafe fn destino(&self) -> Result<()> {
        // SAFETY: el búfer pertenece a la cadena, que vive tanto como el contexto.
        unsafe {
            let Some(cadena) = &self.cadena else { return Ok(()) };
            let superficie: IDXGISurface = cadena.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let bmp = self.ctx.CreateBitmapFromDxgiSurface(&superficie, Some(&props))?;
            self.ctx.SetTarget(&bmp);
        }
        Ok(())
    }

    /// Duerme hasta el próximo refresco del monitor donde está la ventana.
    pub fn esperar_refresco(&self) {
        // SAFETY: consultas y espera sobre la cadena propia.
        unsafe {
            let monitor = self.cadena.as_ref().and_then(|c| c.GetContainingOutput().ok());
            if monitor.is_none_or(|m| m.WaitForVBlank().is_err()) {
                let _ = DwmFlush();
            }
        }
    }

    pub fn redimensionar(&self) {
        // SAFETY: se suelta el destino antes de cambiar el tamaño de los búferes.
        unsafe {
            self.ctx.SetTarget(None);
            if self.cadena.as_ref().is_some_and(|c| c.ResizeBuffers(0, 0, 0, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0)).is_ok()) {
                let _ = self.destino();
            }
        }
    }

    pub fn empezar(&self, fondo: Rgb) {
        // SAFETY: cada `empezar` se cierra con `terminar`.
        unsafe {
            self.ctx.BeginDraw();
            self.ctx.Clear(Some(&color(fondo)));
        }
    }

    pub fn terminar(&self) {
        // SAFETY: cierra el dibujo abierto por `empezar`.
        unsafe {
            let _ = self.ctx.EndDraw(None, None);
            if let Some(c) = &self.cadena {
                let _ = c.Present(1, DXGI_PRESENT(0));
            }
        }
    }

    fn brocha(&self, c: Rgb) -> &ID2D1SolidColorBrush {
        // SAFETY: cambia el color de un pincel propio.
        unsafe { self.pincel.SetColor(&color(c)) };
        &self.pincel
    }

    pub fn caja(&self, r: D2D_RECT_F, radio: f32, c: Rgb) {
        let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: radio, radiusY: radio };
        // SAFETY: dibujo entre `empezar` y `terminar`.
        unsafe { self.ctx.FillRoundedRectangle(&rr, self.brocha(c)) }
    }

    /// Caja translúcida.
    pub fn velo(&self, r: D2D_RECT_F, c: Rgb, a: f32) {
        // SAFETY: dibujo entre `empezar` y `terminar`.
        unsafe {
            self.pincel.SetColor(&D2D1_COLOR_F { a, ..color(c) });
            self.ctx.FillRectangle(&r, &self.pincel);
        }
    }

    pub fn contorno(&self, r: D2D_RECT_F, radio: f32, c: Rgb, grosor: f32) {
        let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: radio, radiusY: radio };
        // SAFETY: dibujo entre `empezar` y `terminar`.
        unsafe { self.ctx.DrawRoundedRectangle(&rr, self.brocha(c), grosor, None) }
    }

    /// Redondea las esquinas de lo ya dibujado en `r` pintando por fuera con el color del fondo.
    pub fn esquinas(&self, r: D2D_RECT_F, radio: f32, fondo: Rgb) {
        let m = radio / 2.0;
        let fuera = rect(r.left - m, r.top - m, r.right + m, r.bottom + m);
        self.contorno(fuera, radio + m, fondo, radio);
    }

    pub fn recortar(&self, r: D2D_RECT_F) {
        // SAFETY: se cierra con `soltar_recorte`.
        unsafe { self.ctx.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED) }
    }

    pub fn soltar_recorte(&self) {
        // SAFETY: cierra el último `recortar`.
        unsafe { self.ctx.PopAxisAlignedClip() }
    }

    /// Pinta `bmp` en `destino`, girado `giro` grados alrededor del centro de `destino`.
    /// `rapido`: mientras se anima sin tarjeta gráfica, el filtro bueno tarda demasiado.
    pub fn imagen(&self, bmp: &ID2D1Bitmap1, destino: D2D_RECT_F, giro: f32, espejo: bool, origen: Option<D2D_RECT_F>, rapido: bool) {
        let filtro = if rapido && !self.grafica { D2D1_INTERPOLATION_MODE_LINEAR } else { D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
        let centro = windows_numerics::Vector2 { x: (destino.left + destino.right) / 2.0, y: (destino.top + destino.bottom) / 2.0 };
        // SAFETY: dibujo entre `empezar` y `terminar`; la transformación se restaura.
        unsafe {
            if giro != 0.0 || espejo {
                // Primero gira y después voltea.
                let volteo = if espejo { Matrix3x2 { m11: -1.0, m12: 0.0, m21: 0.0, m22: 1.0, m31: 2.0 * centro.x, m32: 0.0 } } else { Matrix3x2::identity() };
                self.ctx.SetTransform(&(Matrix3x2::rotation_around(giro, centro) * volteo));
            }
            self.ctx.DrawBitmap(bmp, Some(&destino), 1.0, filtro, origen.as_ref().map(|o| o as *const _), None);
            self.ctx.SetTransform(&Matrix3x2::identity());
        }
    }

    pub fn bitmap(&self, ancho: u32, alto: u32, bgra: &[u8]) -> Result<ID2D1Bitmap1> {
        assert!(bgra.len() >= ancho as usize * alto as usize * 4);
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        // SAFETY: el búfer tiene al menos ancho × alto × 4 bytes (comprobado arriba).
        unsafe {
            self.ctx.CreateBitmap(D2D_SIZE_U { width: ancho, height: alto }, Some(bgra.as_ptr().cast()), ancho * 4, &props)
        }
    }

    /// Los píxeles BGRA de un trozo de una imagen ya subida: para el cuentagotas y guardar un cuadro.
    pub fn leer(&self, bmp: &ID2D1Bitmap1, x: u32, y: u32, ancho: u32, alto: u32) -> Option<Vec<u8>> {
        let props = D2D1_BITMAP_PROPERTIES1 {
            // SAFETY: consulta a un bitmap propio.
            pixelFormat: unsafe { bmp.GetPixelFormat() },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        // SAFETY: la copia mide lo pedido y cada fila se lee dentro de su paso.
        unsafe {
            let copia = self.ctx.CreateBitmap(D2D_SIZE_U { width: ancho, height: alto }, None, 0, &props).ok()?;
            let zona = D2D_RECT_U { left: x, top: y, right: x + ancho, bottom: y + alto };
            copia.CopyFromBitmap(None, bmp, Some(&zona)).ok()?;
            let mapa = copia.Map(D2D1_MAP_OPTIONS_READ).ok()?;
            let mut v = Vec::with_capacity(ancho as usize * alto as usize * 4);
            for fila in 0..alto as usize {
                v.extend_from_slice(std::slice::from_raw_parts(mapa.bits.add(fila * mapa.pitch as usize), ancho as usize * 4));
            }
            let _ = copia.Unmap();
            Some(v)
        }
    }

    /// Lado máximo de imagen que admite la tarjeta.
    pub fn lado_maximo(&self) -> u32 {
        // SAFETY: consulta sin efectos.
        unsafe { self.ctx.GetMaximumBitmapSize() }
    }

    fn formato(&mut self, familia: &str, medida: f32) -> Option<IDWriteTextFormat> {
        let clave = (familia.to_string(), (medida * 4.0) as u32);
        if let Some(f) = self.formatos.get(&clave) {
            return Some(f.clone());
        }
        // SAFETY: creación y ajuste de un formato de texto.
        let f = unsafe {
            let f = self
                .texto
                .CreateTextFormat(&HSTRING::from(familia), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, medida, w!("en-us"))
                .ok()?;
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            if familia != ICONOS
                && let Ok(puntos) = self.texto.CreateEllipsisTrimmingSign(&f)
            {
                let corte = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
                let _ = f.SetTrimming(&corte, &puntos);
            }
            f
        };
        self.formatos.insert(clave, f.clone());
        Some(f)
    }

    pub fn texto(&mut self, s: &str, familia: &str, medida: f32, r: D2D_RECT_F, c: Rgb, al: Alinear) {
        let Some(f) = self.formato(familia, medida) else { return };
        let utf16: Vec<u16> = s.encode_utf16().collect();
        // SAFETY: dibujo entre `empezar` y `terminar`.
        unsafe {
            let _ = f.SetTextAlignment(match al {
                Alinear::Izquierda => DWRITE_TEXT_ALIGNMENT_LEADING,
                Alinear::Centro => DWRITE_TEXT_ALIGNMENT_CENTER,
                Alinear::Derecha => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            self.ctx.DrawText(&utf16, &f, &r, self.brocha(c), D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    pub fn ancho_texto(&mut self, s: &str, familia: &str, medida: f32) -> f32 {
        let Some(f) = self.formato(familia, medida) else { return 0.0 };
        let utf16: Vec<u16> = s.encode_utf16().collect();
        // SAFETY: la disposición solo se usa para medir.
        unsafe {
            let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            let Ok(d) = self.texto.CreateTextLayout(&utf16, &f, 10_000.0, 100.0) else { return 0.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = d.GetMetrics(&mut m);
            m.widthIncludingTrailingWhitespace.ceil() + 1.0
        }
    }
}
