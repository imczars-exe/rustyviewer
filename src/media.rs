//! Fotos (WIC), video (Media Foundation) y miniaturas (las del Explorador).

use crate::files;
use crate::gfx::Gfx;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HWND, LPARAM, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows::Win32::Graphics::Gdi::{DeleteObject, HPALETTE};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{BSTR, Error, GUID, HSTRING, Interface, PCWSTR, Result, w};
use windows_core::implement;
use std::sync::atomic::{AtomicUsize, Ordering};
use jxl::api::{AlphaMode, Event, JxlColorType, JxlDataFormat, JxlDecoder, JxlDecoderOptions, JxlOutputBuffer, JxlParallelRunner, JxlParallelRunnerFun, JxlPixelFormat};
use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;
use zune_png::PngDecoder;

/// Memoria máxima para los cuadros de un GIF animado.
const MAX_GIF: usize = 256 << 20;

pub struct Foto {
    /// Cuadros y su duración en ms (una foto normal tiene uno; WebP y AVIF animados, solo el actual).
    pub cuadros: Vec<(ID2D1Bitmap1, u32)>,
    pub ancho: u32,
    pub alto: u32,
    /// Giro y volteo que indica la cámara (EXIF).
    pub giro: f32,
    pub espejo: bool,
    animacion: Option<Animacion>,
}

impl Foto {
    pub fn animada(&self) -> bool {
        self.cuadros.len() > 1 || self.animacion.is_some()
    }

    /// Pasa al cuadro siguiente y devuelve cuánto dura; `None` si ya no se puede seguir.
    pub fn avanzar(&mut self, gfx: &Gfx, cuadro: &mut usize) -> Option<u32> {
        if let Some(a) = &mut self.animacion {
            let (ancho, alto, bgra, ms) = a.siguiente(gfx.lado_maximo()).ok()?;
            self.cuadros[0] = (gfx.bitmap(ancho, alto, &bgra).ok()?, ms);
        } else {
            *cuadro = (*cuadro + 1) % self.cuadros.len();
        }
        Some(self.cuadros[*cuadro].1)
    }
}

/// Los navegadores tratan las esperas casi nulas como 100 ms.
fn espera(ms: u32) -> u32 {
    if ms <= 10 { 100 } else { ms }
}

/// WebP o AVIF animado: se decodifica cuadro a cuadro, desde una copia en memoria para no retener el archivo.
// shortcut: se decodifica en el hilo de la ventana; pasarlo a otro si las animaciones muy grandes la frenan.
enum Animacion {
    WebP { wic: IWICImagingFactory, dec: IWICBitmapDecoder, cuantos: u32, i: u32 },
    Avif { lector: IMFSourceReader, ancho: u32, alto: u32 },
}

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

impl Animacion {
    fn webp(wic: &IWICImagingFactory, datos: &[u8]) -> Result<Self> {
        // SAFETY: objetos locales; el flujo guarda su propia copia de los datos.
        unsafe {
            let flujo = SHCreateMemStream(Some(datos)).ok_or_else(Error::empty)?;
            let dec = wic.CreateDecoderFromStream(&flujo, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
            let cuantos = dec.GetFrameCount()?;
            Ok(Self::WebP { wic: wic.clone(), dec, cuantos, i: 0 })
        }
    }

    /// WIC solo ve la imagen fija: la secuencia se lee como el video que es. `ancho` y `alto` son
    /// los de la imagen fija, porque el decodificador redondea a pares.
    // shortcut: sin transparencia (el AV1 de Windows no lee la pista alfa, ni WIC en las fijas); usar otro decodificador si hace falta.
    fn avif(mut datos: Vec<u8>, ancho: u32, alto: u32) -> Result<Self> {
        preparar_avif(&mut datos, 0);
        iniciar_mf();
        // SAFETY: objetos locales; el flujo guarda su propia copia de los datos.
        unsafe {
            let flujo = MFCreateMFByteStreamOnStream(&SHCreateMemStream(Some(&datos)).ok_or_else(Error::empty)?)?;
            flujo.cast::<IMFAttributes>()?.SetString(&MF_BYTESTREAM_CONTENT_TYPE, w!("video/mp4"))?;
            let mut atributos = None;
            MFCreateAttributes(&mut atributos, 2)?;
            let atributos = atributos.ok_or_else(Error::empty)?;
            atributos.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
            // Sin esto iguala la duración de todos los cuadros.
            atributos.SetUINT32(&MF_XVP_DISABLE_FRC, 1)?;
            let lector = MFCreateSourceReaderFromByteStream(&flujo, &atributos)?;
            let tipo = MFCreateMediaType()?;
            tipo.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            tipo.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            lector.SetCurrentMediaType(VIDEO, None, &tipo)?;
            Ok(Self::Avif { lector, ancho, alto })
        }
    }

    /// Ancho, alto, BGRA premultiplicado y duración en ms. Tras el último vuelve al primero.
    fn siguiente(&mut self, maximo: u32) -> Result<(u32, u32, Vec<u8>, u32)> {
        // SAFETY: objetos propios; el búfer de Media Foundation solo se lee mientras está bloqueado.
        unsafe {
            match self {
                Self::WebP { wic, dec, cuantos, i } => {
                    // WIC ya entrega cada cuadro compuesto sobre los anteriores.
                    let cuadro = dec.GetFrame(*i)?;
                    *i = (*i + 1) % *cuantos;
                    let ms = cuadro.GetMetadataQueryReader().ok().and_then(|m| numero(&m, w!("/ANMF/FrameDuration"))).unwrap_or(100);
                    let (ancho, alto, bgra) = pixeles(wic, &cuadro.cast()?, maximo)?;
                    Ok((ancho, alto, bgra, espera(ms)))
                }
                Self::Avif { lector, ancho, alto } => {
                    let mut vueltas = 0;
                    let muestra = loop {
                        let (mut avisos, mut muestra) = (0, None);
                        lector.ReadSample(VIDEO, 0, None, Some(&mut avisos), None, Some(&mut muestra))?;
                        if let Some(m) = muestra {
                            break m;
                        }
                        if avisos & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                            vueltas += 1;
                            if vueltas > 1 {
                                return Err(Error::empty());
                            }
                            lector.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(0i64))?;
                        }
                    };
                    let medidas = lector.GetCurrentMediaType(VIDEO)?.GetUINT64(&MF_MT_FRAME_SIZE)?;
                    let fila = (medidas >> 32) as usize * 4;
                    let (w, h) = ((*ancho).min((medidas >> 32) as u32), (*alto).min(medidas as u32));
                    let ms = (muestra.GetSampleDuration().unwrap_or(1_000_000) as f64 / 10_000.0).round() as u32;
                    let bufer = muestra.ConvertToContiguousBuffer()?;
                    let (mut p, mut n) = (std::ptr::null_mut(), 0);
                    bufer.Lock(&mut p, None, Some(&mut n))?;
                    let bgra = (n as usize >= fila * medidas as u32 as usize && w > 0 && h > 0)
                        .then(|| std::slice::from_raw_parts(p, n as usize).chunks_exact(fila).take(h as usize).flat_map(|f| &f[..w as usize * 4]).copied().collect());
                    bufer.Unlock()?;
                    Ok((w, h, bgra.ok_or_else(Error::empty)?, espera(ms)))
                }
            }
        }
    }
}

/// ¿Lleva una secuencia (marca `avis`) y no solo una imagen fija?
fn es_secuencia(datos: &[u8]) -> bool {
    let largo = datos.first_chunk::<4>().map_or(0, |n| u32::from_be_bytes(*n) as usize);
    datos.get(8..largo).is_some_and(|marcas| marcas.chunks_exact(4).any(|m| m == b"avis"))
}

/// Retoca las cajas de una secuencia AVIF para que Media Foundation la lea como un MP4: deja solo la
/// pista de imagen, la declara de video y quita las duraciones "desconocidas" (todo unos), que lo cuelgan.
fn preparar_avif(mut b: &mut [u8], nivel: u8) {
    while let Some(corto) = b.first_chunk::<4>() {
        let (cabeza, largo) = match u32::from_be_bytes(*corto) as usize {
            0 => (8, b.len()),
            1 => (16, b.get(8..16).map_or(0, |n| u64::from_be_bytes(n.try_into().unwrap()) as usize)),
            n => (8, n),
        };
        if largo < cabeza || largo > b.len() {
            return;
        }
        let (caja, resto) = b.split_at_mut(largo);
        b = resto;
        let tipo: [u8; 4] = caja[4..8].try_into().unwrap();
        let de_imagen = |c: &[u8]| c.windows(16).any(|v| v.starts_with(b"hdlr") && v.ends_with(b"pict"));
        match &tipo {
            b"trak" if !de_imagen(caja) => caja[4..8].copy_from_slice(b"free"),
            b"meta" => caja[4..8].copy_from_slice(b"free"),
            // moov > trak > mdia: más hondo no hay nada que tocar, y sin tope un archivo trucado desborda la pila.
            b"moov" | b"trak" | b"mdia" if nivel < 3 => preparar_avif(&mut caja[cabeza..], nivel + 1),
            b"hdlr" => {
                if let Some(clase) = caja.get_mut(cabeza + 8..cabeza + 12) {
                    clase.copy_from_slice(b"vide");
                }
            }
            b"mvhd" | b"tkhd" => {
                let larga = caja.get(cabeza) == Some(&1);
                let (donde, n) = match (&tipo == b"tkhd", larga) {
                    (true, true) => (28, 8),
                    (true, false) => (20, 4),
                    (false, true) => (24, 8),
                    (false, false) => (16, 4),
                };
                if let Some(duracion) = caja.get_mut(cabeza + donde..cabeza + donde + n)
                    && duracion.iter().all(|&x| x == 255)
                {
                    duracion.fill(0);
                    duracion[n - 1] = 1;
                }
            }
            _ => {}
        }
    }
}

fn fabrica() -> Result<IWICImagingFactory> {
    // SAFETY: COM ya está iniciado en el hilo que llama.
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

unsafe fn numero(lector: &IWICMetadataQueryReader, nombre: PCWSTR) -> Option<u32> {
    let mut v = PROPVARIANT::default();
    // SAFETY: `v` es una salida local; se libera sola.
    unsafe { lector.GetMetadataByName(nombre, &mut v).ok()? };
    u32::try_from(&v).ok()
}

/// Convierte a BGRA premultiplicado, reduciendo si algún lado pasa de `maximo`.
unsafe fn pixeles(wic: &IWICImagingFactory, origen: &IWICBitmapSource, maximo: u32) -> Result<(u32, u32, Vec<u8>)> {
    // SAFETY: objetos WIC locales; el búfer se dimensiona con el tamaño que devuelven.
    unsafe {
        let conv = wic.CreateFormatConverter()?;
        conv.Initialize(origen, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let (mut ancho, mut alto) = (0, 0);
        conv.GetSize(&mut ancho, &mut alto)?;
        let mut fuente: IWICBitmapSource = conv.cast()?;
        if ancho.max(alto) > maximo {
            let e = maximo as f64 / ancho.max(alto) as f64;
            (ancho, alto) = (((ancho as f64 * e) as u32).max(1), ((alto as f64 * e) as u32).max(1));
            let escala = wic.CreateBitmapScaler()?;
            escala.Initialize(&fuente, ancho, alto, WICBitmapInterpolationModeFant)?;
            fuente = escala.cast()?;
        }
        let bytes = (ancho as usize).checked_mul(alto as usize).and_then(|n| n.checked_mul(4)).filter(|&n| n <= 1 << 30);
        let mut bgra = vec![0; bytes.ok_or_else(Error::empty)?];
        fuente.CopyPixels(std::ptr::null(), ancho * 4, &mut bgra)?;
        Ok((ancho, alto, bgra))
    }
}

/// Un ICO trae la misma imagen en varios tamaños: vale la mayor. Del resto, el primer cuadro.
unsafe fn principal(dec: &IWICBitmapDecoder) -> Result<IWICBitmapFrameDecode> {
    // SAFETY: consultas a un decodificador propio.
    unsafe {
        let mut mejor = dec.GetFrame(0)?;
        if dec.GetContainerFormat()? == GUID_ContainerFormatIco {
            let ancho = |c: &IWICBitmapFrameDecode| {
                let (mut w, mut h) = (0, 0);
                c.GetSize(&mut w, &mut h).map(|()| w)
            };
            for i in 1..dec.GetFrameCount()? {
                let otro = dec.GetFrame(i)?;
                if ancho(&otro)? > ancho(&mejor)? {
                    mejor = otro;
                }
            }
        }
        Ok(mejor)
    }
}

/// Lado mayor de lo que se decodifica: el de las texturas de Direct3D 11.
const LADO: u32 = 16_384;

/// Una foto fija ya decodificada, lista para subirla al dibujo desde el hilo de la ventana.
pub struct Fija {
    pub ancho: u32,
    pub alto: u32,
    pub giro: f32,
    pub espejo: bool,
    /// BGRA premultiplicado.
    pub bgra: Vec<u8>,
}

pub enum Decodificada {
    Fija(Fija),
    /// GIF, WebP o AVIF animado: lo abre `foto` en el hilo de la ventana.
    Otra,
    /// No se pudo abrir.
    Rota,
}

/// Ancho y alto, leyendo solo la cabecera.
pub fn medidas(ruta: &Path) -> Option<(u32, u32)> {
    if files::extension(ruta) == "psd" {
        let mut cabecera = [0; 26];
        std::io::Read::read_exact(&mut std::fs::File::open(ruta).ok()?, &mut cabecera).ok()?;
        return crate::extras::medidas_psd(&cabecera);
    }
    if es_jxl(ruta) {
        return jxl_medidas(ruta);
    }
    let wic = fabrica().ok()?;
    let (mut ancho, mut alto) = (0, 0);
    // SAFETY: decodificador local y salidas locales.
    unsafe {
        let dec = wic.CreateDecoderFromFilename(&HSTRING::from(ruta), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        dec.GetFrame(0).ok()?.GetSize(&mut ancho, &mut alto).ok()?;
    }
    Some((ancho, alto))
}

/// Decodifica sin tocar el dibujo, para hacerlo en otro hilo.
/// Lo que se decodifica sin Windows: JPEG XL y PSD. `None` si es de otro formato.
fn propio(ruta: &Path) -> Option<Result<(u32, u32, Vec<u8>)>> {
    let hecho = if es_jxl(ruta) {
        jxl(ruta)
    } else if files::extension(ruta) == "psd" {
        std::fs::read(ruta).ok().and_then(|d| crate::extras::psd(&d))
    } else {
        return None;
    };
    Some(hecho.ok_or_else(Error::empty))
}

pub fn decodificar(ruta: &Path) -> Result<Decodificada> {
    // El SVG lo dibuja Direct2D, que solo se puede usar en el hilo de la ventana.
    if files::extension(ruta) == "svg" {
        return Ok(Decodificada::Otra);
    }
    if let Some(hecho) = propio(ruta) {
        let (ancho, alto, bgra) = hecho?;
        return Ok(Decodificada::Fija(Fija { ancho, alto, giro: 0.0, espejo: false, bgra }));
    }
    let wic = fabrica()?;
    // SAFETY: decodificación con objetos locales.
    unsafe {
        let dec = wic.CreateDecoderFromFilename(&HSTRING::from(ruta), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        let formato = dec.GetContainerFormat()?;
        let varios = dec.GetFrameCount()? > 1;
        if (varios && (formato == GUID_ContainerFormatGif || formato == GUID_ContainerFormatWebp))
            || (formato == GUID_ContainerFormatHeif && std::fs::read(ruta).is_ok_and(|d| es_secuencia(&d)))
        {
            return Ok(Decodificada::Otra);
        }
        let cuadro = principal(&dec)?;
        let (giro, espejo) = postura(&cuadro);
        // Un RAW trae dentro la foto ya revelada por la cámara: sale al momento, revelarlo tarda segundos.
        if files::RAW.contains(&files::extension(ruta).as_str())
            && let Ok(previa) = dec.GetPreview()
            && let Ok((ancho, alto, bgra)) = pixeles(&wic, &previa, LADO)
            && ancho.max(alto) >= 1600
        {
            return Ok(Decodificada::Fija(Fija { ancho, alto, giro, espejo, bgra }));
        }
        // Con PNG, JPEG progresivo y WebP Windows tarda bastante más; si el otro no puede, se usa el de Windows.
        let rapido = if formato == GUID_ContainerFormatPng {
            png(ruta)
        } else if formato == GUID_ContainerFormatJpeg {
            jpeg_progresivo(ruta)
        } else if formato == GUID_ContainerFormatWebp {
            webp(ruta)
        } else {
            None
        };
        let (ancho, alto, bgra) = match rapido {
            Some(r) => r,
            None => pixeles(&wic, &cuadro.cast()?, LADO)?,
        };
        Ok(Decodificada::Fija(Fija { ancho, alto, giro, espejo, bgra }))
    }
}

/// El giro y volteo que apuntó la cámara (EXIF).
unsafe fn postura(cuadro: &IWICBitmapFrameDecode) -> (f32, bool) {
    // SAFETY: consulta a un cuadro propio.
    let orientacion = unsafe { cuadro.GetMetadataQueryReader().ok().and_then(|m| numero(&m, w!("System.Photo.Orientation"))) };
    files::de_orientacion(orientacion.unwrap_or(1))
}

/// La imagen girada y volteada como se ve.
unsafe fn girada(wic: &IWICImagingFactory, mut imagen: IWICBitmapSource, giro: f32, espejo: bool) -> Result<IWICBitmapSource> {
    let vueltas = (giro / 90.0).round() as usize % 4;
    let pasos = [
        (vueltas != 0).then(|| [WICBitmapTransformRotate90, WICBitmapTransformRotate180, WICBitmapTransformRotate270][vueltas - 1]),
        espejo.then_some(WICBitmapTransformFlipHorizontal),
    ];
    // SAFETY: cada paso lee del anterior, ya entero en memoria.
    unsafe {
        for paso in pasos.into_iter().flatten() {
            let entera: IWICBitmapSource = wic.CreateBitmapFromSource(&imagen, WICBitmapCacheOnLoad)?.cast()?;
            let g = wic.CreateBitmapFlipRotator()?;
            g.Initialize(&entera, paso)?;
            imagen = g.cast()?;
        }
    }
    Ok(imagen)
}

/// PNG con `zune-png`. `None` si no puede (roto, o más grande que `LADO`).
fn png(ruta: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let datos = std::fs::read(ruta).ok()?;
    // Un archivo trucado no debe llevarse el hilo que decodifica.
    std::panic::catch_unwind(|| {
        let opciones = DecoderOptions::default().png_set_strip_to_8bit(true).png_set_add_alpha_channel(true).set_max_width(LADO as usize).set_max_height(LADO as usize);
        let mut dec = PngDecoder::new_with_options(ZCursor::new(datos.as_slice()), opciones);
        let mut puntos = dec.decode_raw().ok()?;
        let (ancho, alto) = dec.dimensions()?;
        let canales = dec.colorspace()?.num_components();
        let total = ancho.checked_mul(alto)?;
        if total == 0 || puntos.len() != total.checked_mul(canales)? {
            return None;
        }
        if canales == 2 {
            puntos = puntos.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect();
        } else if canales != 4 {
            return None;
        }
        a_bgra(&mut puntos, canales == 4);
        Some((ancho as u32, alto as u32, puntos))
    })
    .ok()
    .flatten()
}

/// JPEG progresivo con `zune-jpeg`. `None` si es de otro tipo o no puede: los demás los lee Windows igual de rápido.
fn jpeg_progresivo(ruta: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let datos = std::fs::read(ruta).ok()?;
    if !es_progresivo(&datos) {
        return None;
    }
    // Un archivo trucado no debe llevarse el hilo que decodifica.
    std::panic::catch_unwind(|| {
        let opciones = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::BGRA).set_max_width(LADO as usize).set_max_height(LADO as usize);
        let mut dec = JpegDecoder::new_with_options(ZCursor::new(datos.as_slice()), opciones);
        let puntos = dec.decode().ok()?;
        let (ancho, alto) = dec.dimensions()?;
        (puntos.len() == ancho.checked_mul(alto)?.checked_mul(4)?).then_some((ancho as u32, alto as u32, puntos))
    })
    .ok()
    .flatten()
}

/// Recorre las cabeceras hasta la del cuadro: progresivo, de 8 bits y en color (ni CMYK ni gris).
fn es_progresivo(datos: &[u8]) -> bool {
    let mut i = 2;
    while let Some(&[0xFF, marca, a, b]) = datos.get(i..i + 4) {
        match marca {
            0xFF => i += 1,
            0xC2 => return datos.get(i + 4) == Some(&8) && datos.get(i + 9) == Some(&3),
            // Otro tipo de cuadro, o ya empiezan los datos.
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF | 0xDA => return false,
            _ => i += 2 + u16::from_be_bytes([a, b]) as usize,
        }
    }
    false
}

/// WebP quieto con `libwebp`, la librería de Google: unas tres veces más rápida que Windows.
/// `None` si no puede (roto o animado).
fn webp(ruta: &Path) -> Option<(u32, u32, Vec<u8>)> {
    use libwebp_sys::{VP8StatusCode, WEBP_CSP_MODE, WebPDecode, WebPDecoderConfig, WebPGetFeatures, WebPInitDecoderConfig};
    let datos = std::fs::read(ruta).ok()?;
    // SAFETY: `datos` vive durante las llamadas y el destino mide justo `stride * alto`.
    unsafe {
        let mut c: WebPDecoderConfig = std::mem::zeroed();
        if !WebPInitDecoderConfig(&mut c) || WebPGetFeatures(datos.as_ptr(), datos.len(), &mut c.input) != VP8StatusCode::VP8_STATUS_OK {
            return None;
        }
        let (ancho, alto) = (u32::try_from(c.input.width).ok()?, u32::try_from(c.input.height).ok()?);
        if ancho == 0 || alto == 0 || ancho.max(alto) > LADO {
            return None;
        }
        let mut puntos = vec![0u8; ancho as usize * alto as usize * 4];
        c.options.use_threads = 1;
        c.output.colorspace = WEBP_CSP_MODE::MODE_bgrA;
        c.output.is_external_memory = 1;
        c.output.u.RGBA.rgba = puntos.as_mut_ptr();
        c.output.u.RGBA.stride = (ancho * 4) as i32;
        c.output.u.RGBA.size = puntos.len();
        (WebPDecode(datos.as_ptr(), datos.len(), &mut c) == VP8StatusCode::VP8_STATUS_OK).then_some((ancho, alto, puntos))
    }
}

/// RGBA a BGRA premultiplicado, repartido entre los núcleos.
fn a_bgra(puntos: &mut [u8], cambiar: bool) {
    let nucleos = std::thread::available_parallelism().map_or(1, |n| n.get());
    let trozo = (puntos.len() / 4).div_ceil(nucleos).max(1) * 4;
    std::thread::scope(|s| {
        for parte in puntos.chunks_mut(trozo) {
            s.spawn(move || premultiplicar(parte, cambiar));
        }
    });
}

fn es_jxl(ruta: &Path) -> bool {
    crate::files::extension(ruta) == "jxl"
}

/// Reparte entre los núcleos las tareas que pide el lector de JPEG XL.
struct Hilos(usize);

impl JxlParallelRunner for Hilos {
    fn run(&mut self, num: usize, fun: &JxlParallelRunnerFun) -> jxl::error::Result<()> {
        let siguiente = AtomicUsize::new(0);
        std::thread::scope(|s| {
            let hilos: Vec<_> = (0..self.0.min(num))
                .map(|_| {
                    s.spawn(|| loop {
                        let i = siguiente.fetch_add(1, Ordering::Relaxed);
                        if i >= num {
                            return Ok(());
                        }
                        fun(i)?;
                    })
                })
                .collect();
            hilos.into_iter().try_for_each(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
        })
    }

    fn num_threads(&self) -> usize {
        self.0
    }
}

/// JPEG XL: Windows no lo trae de fábrica, así que lo lee `jxl`, el decodificador en Rust de libjxl.
/// Ya sale girado, en BGRA y premultiplicado.
/// shortcut: de una animación solo se ve el primer cuadro; no abre CMYK ni más de `LADO`; y un archivo
/// HDR o de gama ancha no se convierte a sRGB (la librería no deja pedirlo todavía).
fn jxl(ruta: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let datos = std::fs::read(ruta).ok()?;
    // Un archivo dañado no debe llevarse el hilo que decodifica.
    std::panic::catch_unwind(|| {
        let mut entrada = datos.as_slice();
        let mut hilos = Hilos(std::thread::available_parallelism().map_or(1, |n| n.get()));
        let mut opciones = JxlDecoderOptions::default();
        opciones.alpha_mode = AlphaMode::Premultiplied;
        let mut dec = JxlDecoder::new(opciones);
        let (mut ancho, mut alto) = (0, 0);
        let mut puntos = Vec::new();
        loop {
            let paso = if puntos.is_empty() {
                dec.process(&mut entrada, None, Some(&mut hilos))
            } else {
                let mut destino = [JxlOutputBuffer::new(&mut puntos, alto, ancho * 4)];
                dec.process(&mut entrada, Some(&mut destino), Some(&mut hilos))
            };
            match paso.ok()? {
                Event::BasicInfo => {
                    let info = dec.basic_info()?;
                    (ancho, alto) = info.size;
                    let lado = LADO as usize;
                    if ancho == 0 || alto == 0 || ancho > lado || alto > lado || info.extra_channels.iter().any(|c| format!("{:?}", c.ec_type) == "Black") {
                        return None;
                    }
                    let extra_channel_format = vec![None; info.extra_channels.len()];
                    let color_data_format = Some(JxlDataFormat::U8 { bit_depth: 8 });
                    dec.set_pixel_format(JxlPixelFormat { color_type: JxlColorType::Bgra, color_data_format, extra_channel_format }).ok()?;
                }
                Event::FrameHeader => puntos = vec![0; ancho * alto * 4],
                Event::FrameComplete { .. } => return Some((ancho as u32, alto as u32, puntos)),
                // Sin más datos que darle, el archivo está cortado.
                Event::NeedMoreInput { .. } if !entrada.is_empty() => {}
                _ => return None,
            }
        }
    })
    .ok()
    .flatten()
}

/// Ancho y alto de un JPEG XL, leyendo solo la cabecera.
fn jxl_medidas(ruta: &Path) -> Option<(u32, u32)> {
    let mut entrada = std::io::BufReader::new(std::fs::File::open(ruta).ok()?);
    let mut dec = JxlDecoder::new(JxlDecoderOptions::default());
    match dec.process(&mut entrada, None, None).ok()? {
        Event::BasicInfo => dec.basic_info().map(|i| (i.size.0 as u32, i.size.1 as u32)),
        _ => None,
    }
}

/// Cambia rojo por azul (`cambiar`) y multiplica el color por la transparencia, como hace WIC.
fn premultiplicar(puntos: &mut [u8], cambiar: bool) {
    for p in puntos.chunks_exact_mut(4) {
        if cambiar {
            p.swap(0, 2);
        }
        let a = p[3] as u16;
        if a != 255 {
            for c in &mut p[..3] {
                *c = ((*c as u16 * a + 127) / 255) as u8;
            }
        }
    }
}

pub fn subir(gfx: &Gfx, f: &Fija) -> Result<Foto> {
    Ok(Foto { cuadros: vec![(gfx.bitmap(f.ancho, f.alto, &f.bgra)?, 0)], ancho: f.ancho, alto: f.alto, giro: f.giro, espejo: f.espejo, animacion: None })
}

/// Las animadas; una fija que llegue aquí también se abre.
pub fn foto(gfx: &Gfx, ruta: &Path) -> Result<Foto> {
    if files::extension(ruta) == "svg" {
        return svg(gfx, ruta);
    }
    let wic = fabrica()?;
    // SAFETY: decodificación con objetos locales.
    unsafe {
        let dec = wic.CreateDecoderFromFilename(&HSTRING::from(ruta), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        let cuantos = dec.GetFrameCount()?;
        let formato = dec.GetContainerFormat()?;
        if cuantos > 1 && formato == GUID_ContainerFormatGif {
            return gif(gfx, &wic, &dec, cuantos);
        }
        let cuadro = principal(&dec)?;
        // Si la animación no se puede leer, queda la imagen fija.
        if let Ok(f) = animada(gfx, &wic, ruta, &formato, cuantos, &cuadro) {
            return Ok(f);
        }
        let (giro, espejo) = postura(&cuadro);
        let (ancho, alto, bgra) = pixeles(&wic, &cuadro.cast()?, gfx.lado_maximo())?;
        Ok(Foto { cuadros: vec![(gfx.bitmap(ancho, alto, &bgra)?, 0)], ancho, alto, giro, espejo, animacion: None })
    }
}

/// Los píxeles de una foto, como se ve, para el portapapeles.
pub fn pixeles_girados(ruta: &Path, giro: f32, espejo: bool) -> Result<(u32, u32, Vec<u8>)> {
    let wic = fabrica()?;
    // SAFETY: decodificación con objetos locales.
    unsafe {
        let imagen: IWICBitmapSource = match propio(ruta) {
            Some(hecho) => {
                let (w, h, p) = hecho?;
                wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, w * 4, &p)?.cast()?
            }
            None => principal(&wic.CreateDecoderFromFilename(&HSTRING::from(ruta), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?)?.cast()?,
        };
        let imagen = girada(&wic, imagen, giro, espejo)?;
        pixeles(&wic, &imagen, u32::MAX)
    }
}

/// Un SVG dibujado por Direct2D a buen tamaño.
// shortcut: Direct2D no dibuja el texto ni las hojas de estilo de un SVG.
fn svg(gfx: &Gfx, ruta: &Path) -> Result<Foto> {
    let datos = std::fs::read(ruta).map_err(|_| Error::empty())?;
    let (w, h) = crate::extras::medidas_svg(&String::from_utf8_lossy(&datos)).unwrap_or((512.0, 512.0));
    // Los iconos se ven nítidos al acercar; los dibujos grandes no piden de más.
    let e = (2048.0 / w.max(h)).max(1.0).min(4096.0 / w.max(h));
    let (ancho, alto) = (((w * e) as u32).max(1), ((h * e) as u32).max(1));
    // SAFETY: fuera de un cuadro de la ventana; el destino anterior se restaura.
    unsafe {
        let ctx: ID2D1DeviceContext5 = gfx.ctx.cast()?;
        let flujo = SHCreateMemStream(Some(&datos)).ok_or_else(Error::empty)?;
        let documento = ctx.CreateSvgDocument(&flujo, D2D_SIZE_F { width: w, height: h })?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
            ..Default::default()
        };
        let bmp = ctx.CreateBitmap(D2D_SIZE_U { width: ancho, height: alto }, None, 0, &props)?;
        let antes = ctx.GetTarget().ok();
        ctx.SetTarget(&bmp);
        ctx.BeginDraw();
        ctx.Clear(None);
        ctx.SetTransform(&windows_numerics::Matrix3x2 { m11: e, m12: 0.0, m21: 0.0, m22: e, m31: 0.0, m32: 0.0 });
        ctx.DrawSvgDocument(&documento);
        ctx.SetTransform(&windows_numerics::Matrix3x2::identity());
        let hecho = ctx.EndDraw(None, None);
        ctx.SetTarget(antes.as_ref());
        hecho?;
        Ok(Foto { cuadros: vec![(bmp, 0)], ancho, alto, giro: 0.0, espejo: false, animacion: None })
    }
}

unsafe fn animada(gfx: &Gfx, wic: &IWICImagingFactory, ruta: &Path, formato: &GUID, cuantos: u32, fija: &IWICBitmapFrameDecode) -> Result<Foto> {
    let leer = || std::fs::read(ruta).map_err(|_| Error::empty());
    let mut animacion = if *formato == GUID_ContainerFormatWebp && cuantos > 1 {
        Animacion::webp(wic, &leer()?)?
    } else if *formato == GUID_ContainerFormatHeif {
        let datos = leer()?;
        if !es_secuencia(&datos) {
            return Err(Error::empty());
        }
        let (mut ancho, mut alto) = (0, 0);
        // SAFETY: salidas locales.
        unsafe { fija.GetSize(&mut ancho, &mut alto)? };
        Animacion::avif(datos, ancho, alto)?
    } else {
        return Err(Error::empty());
    };
    let (ancho, alto, bgra, ms) = animacion.siguiente(gfx.lado_maximo())?;
    Ok(Foto { cuadros: vec![(gfx.bitmap(ancho, alto, &bgra)?, ms)], ancho, alto, giro: 0.0, espejo: false, animacion: Some(animacion) })
}

/// Guarda en `destino` el trozo `zona` de `origen` (en fracciones de la imagen ya girada).
/// Si `destino` existe (puede ser el propio original), solo se sustituye cuando la copia está entera.
pub fn guardar_recorte(origen: &Path, destino: &Path, giro: f32, espejo: bool, zona: [f32; 4]) -> std::io::Result<()> {
    let mut aparte = destino.as_os_str().to_owned();
    aparte.push(".tmp");
    let aparte = PathBuf::from(aparte);
    let hecho = escribir_recorte(origen, &aparte, &files::extension(destino), giro, espejo, zona)
        .map_err(std::io::Error::other)
        .and_then(|()| std::fs::rename(&aparte, destino));
    if hecho.is_err() {
        let _ = std::fs::remove_file(&aparte);
    }
    hecho
}

// shortcut: la copia no lleva los metadatos (EXIF, perfil de color) y el JPG usa la calidad de Windows.
fn escribir_recorte(origen: &Path, destino: &Path, ext: &str, giro: f32, espejo: bool, zona: [f32; 4]) -> Result<()> {
    let wic = fabrica()?;
    // SAFETY: decodificación y codificación con objetos locales.
    unsafe {
        let dec = wic.CreateDecoderFromFilename(&HSTRING::from(origen), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        // Entera en memoria: girar leyendo del archivo es lentísimo.
        let entera: IWICBitmapSource = wic.CreateBitmapFromSource(&principal(&dec)?, WICBitmapCacheOnLoad)?.cast()?;
        let imagen = girada(&wic, entera, giro, espejo)?;
        let (mut ancho, mut alto) = (0, 0);
        imagen.GetSize(&mut ancho, &mut alto)?;
        let (x, y, w, h) = files::en_pixeles(zona, ancho, alto);
        let trozo = wic.CreateBitmapClipper()?;
        trozo.Initialize(&imagen, &WICRect { X: x as i32, Y: y as i32, Width: w as i32, Height: h as i32 })?;

        escribir(&wic, &trozo.cast()?, destino, ext)
    }
}

unsafe fn escribir(wic: &IWICImagingFactory, imagen: &IWICBitmapSource, destino: &Path, ext: &str) -> Result<()> {
    // SAFETY: codificación con objetos locales.
    unsafe {
        let (mut w, mut h) = (0, 0);
        imagen.GetSize(&mut w, &mut h)?;
        let (contenedor, mut pixel) = match ext {
            "jpg" | "jpeg" => (GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR),
            "bmp" => (GUID_ContainerFormatBmp, GUID_WICPixelFormat24bppBGR),
            "tif" | "tiff" => (GUID_ContainerFormatTiff, GUID_WICPixelFormat32bppBGRA),
            _ => (GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA),
        };
        let flujo = wic.CreateStream()?;
        flujo.InitializeFromFilename(&HSTRING::from(destino), GENERIC_WRITE.0)?;
        let codificador = wic.CreateEncoder(&contenedor, std::ptr::null())?;
        codificador.Initialize(&flujo, WICBitmapEncoderNoCache)?;
        let mut cuadro = None;
        codificador.CreateNewFrame(&mut cuadro, std::ptr::null_mut())?;
        let cuadro = cuadro.ok_or_else(Error::empty)?;
        cuadro.Initialize(None)?;
        cuadro.SetSize(w, h)?;
        cuadro.SetPixelFormat(&mut pixel)?;
        let conv = wic.CreateFormatConverter()?;
        conv.Initialize(imagen, &pixel, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        cuadro.WriteSource(&conv, std::ptr::null())?;
        cuadro.Commit()?;
        codificador.Commit()
    }
}

/// Guarda `origen` en el formato de `destino`, con la postura que se ve (`None`: la de la cámara)
/// y el tamaño elegido. No deja nada a medias.
pub fn convertir(origen: &Path, destino: &Path, vista: Option<(f32, bool)>, tamano: u32) -> std::io::Result<()> {
    let mut aparte = destino.as_os_str().to_owned();
    aparte.push(".tmp");
    let aparte = PathBuf::from(aparte);
    let hecho = escribir_convertida(origen, &aparte, &files::extension(destino), vista, tamano).and_then(|()| std::fs::rename(&aparte, destino));
    if hecho.is_err() {
        let _ = std::fs::remove_file(&aparte);
    }
    hecho
}

fn escribir_convertida(origen: &Path, destino: &Path, ext: &str, vista: Option<(f32, bool)>, tamano: u32) -> std::io::Result<()> {
    use std::io::Error as E;
    let wic = fabrica().map_err(E::other)?;
    // SAFETY: decodificación y codificación con objetos locales.
    unsafe {
        let (imagen, camara): (IWICBitmapSource, _) = if let Some(hecho) = propio(origen) {
            let (w, h, p) = hecho.map_err(E::other)?;
            let m = wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, w * 4, &p).map_err(E::other)?;
            (m.cast().map_err(E::other)?, (0.0, false))
        } else {
            let dec = wic.CreateDecoderFromFilename(&HSTRING::from(origen), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).map_err(E::other)?;
            let cuadro = principal(&dec).map_err(E::other)?;
            let camara = postura(&cuadro);
            let entera = wic.CreateBitmapFromSource(&cuadro, WICBitmapCacheOnLoad).map_err(E::other)?;
            (entera.cast().map_err(E::other)?, camara)
        };
        let (giro, espejo) = vista.unwrap_or(camara);
        let mut imagen = girada(&wic, imagen, giro, espejo).map_err(E::other)?;
        let (mut w, mut h) = (0, 0);
        imagen.GetSize(&mut w, &mut h).map_err(E::other)?;
        let (nw, nh) = crate::exportar::medidas_destino(w, h, tamano);
        if (nw, nh) != (w, h) {
            let escala = wic.CreateBitmapScaler().map_err(E::other)?;
            escala.Initialize(&imagen, nw, nh, WICBitmapInterpolationModeFant).map_err(E::other)?;
            imagen = escala.cast().map_err(E::other)?;
        }
        if ext == "webp" {
            std::fs::write(destino, webp_escrito(&wic, &imagen).ok_or_else(|| E::other("webp"))?)
        } else {
            escribir(&wic, &imagen, destino, ext).map_err(E::other)
        }
    }
}

/// Windows no escribe WebP: lo hace `libwebp`, que ya viene para leerlo.
unsafe fn webp_escrito(wic: &IWICImagingFactory, imagen: &IWICBitmapSource) -> Option<Vec<u8>> {
    // SAFETY: el búfer mide ancho × alto × 4 y la salida de libwebp se libera tras copiarla.
    unsafe {
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(imagen, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let (mut w, mut h) = (0, 0);
        conv.GetSize(&mut w, &mut h).ok()?;
        // El formato no admite más.
        if w.max(h) > 16383 {
            return None;
        }
        let mut puntos = vec![0u8; w as usize * h as usize * 4];
        conv.CopyPixels(std::ptr::null(), w * 4, &mut puntos).ok()?;
        let mut salida = std::ptr::null_mut();
        let n = libwebp_sys::WebPEncodeBGRA(puntos.as_ptr(), w as i32, h as i32, (w * 4) as i32, 90.0, &mut salida);
        if n == 0 {
            return None;
        }
        let v = std::slice::from_raw_parts(salida, n).to_vec();
        libwebp_sys::WebPFree(salida.cast());
        Some(v)
    }
}

/// La imagen de una foto para verla al lado de otra, sin pasar por el hilo que adelanta.
pub fn cargar_ya(gfx: &Gfx, ruta: &Path) -> Result<Foto> {
    match decodificar(ruta)? {
        Decodificada::Fija(f) => subir(gfx, &f),
        _ => foto(gfx, ruta),
    }
}

/// Guarda píxeles BGRA opacos (un cuadro de video o de una animación).
pub fn guardar_pixeles(destino: &Path, ancho: u32, alto: u32, bgra: &[u8]) -> Result<()> {
    let wic = fabrica()?;
    // SAFETY: el bitmap copia los píxeles, que miden ancho × alto × 4.
    unsafe {
        let imagen = wic.CreateBitmapFromMemory(ancho, alto, &GUID_WICPixelFormat32bppPBGRA, ancho * 4, bgra)?;
        escribir(&wic, &imagen.cast()?, destino, &files::extension(destino))
    }
}

/// Cada cuadro de un GIF es un parche sobre los anteriores: hay que componerlos.
/// Inicio y ancho visibles de un cuadro: un GIF mal formado puede ponerlo fuera del lienzo.
fn recorte(x: usize, w: usize, ancho: usize) -> (usize, usize) {
    let x = x.min(ancho);
    (x, w.min(ancho - x))
}

unsafe fn gif(gfx: &Gfx, wic: &IWICImagingFactory, dec: &IWICBitmapDecoder, cuantos: u32) -> Result<Foto> {
    // SAFETY: lectura de cuadros y metadatos con objetos locales.
    unsafe {
        let global = dec.GetMetadataQueryReader()?;
        let ancho = numero(&global, w!("/logscrdesc/Width")).unwrap_or(0).min(gfx.lado_maximo()) as usize;
        let alto = numero(&global, w!("/logscrdesc/Height")).unwrap_or(0).min(gfx.lado_maximo()) as usize;
        if ancho == 0 || alto == 0 {
            return Err(Error::empty());
        }
        let mut lienzo = vec![0u8; ancho * alto * 4];
        let mut cuadros = Vec::new();
        for i in 0..cuantos {
            let cuadro = dec.GetFrame(i)?;
            let meta = cuadro.GetMetadataQueryReader()?;
            let x = numero(&meta, w!("/imgdesc/Left")).unwrap_or(0) as usize;
            let y = numero(&meta, w!("/imgdesc/Top")).unwrap_or(0) as usize;
            let ms = numero(&meta, w!("/grctlext/Delay")).unwrap_or(10) * 10;
            let descarte = numero(&meta, w!("/grctlext/Disposal")).unwrap_or(0);
            let (w, h, parche) = pixeles(wic, &cuadro.cast()?, gfx.lado_maximo())?;
            let previo = (descarte == 3).then(|| lienzo.clone());
            let (w, h) = (w as usize, h as usize);
            let (x, columnas) = recorte(x, w, ancho);
            for fila in 0..h.min(alto.saturating_sub(y)) {
                let destino = &mut lienzo[((y + fila) * ancho + x) * 4..][..columnas * 4];
                for (d, o) in destino.chunks_exact_mut(4).zip(parche[fila * w * 4..].chunks_exact(4)) {
                    if o[3] != 0 {
                        d.copy_from_slice(o);
                    }
                }
            }
            cuadros.push((gfx.bitmap(ancho as u32, alto as u32, &lienzo)?, espera(ms)));
            if (cuadros.len() + 1) * lienzo.len() > MAX_GIF {
                break;
            }
            if descarte == 2 {
                for fila in 0..h.min(alto.saturating_sub(y)) {
                    lienzo[((y + fila) * ancho + x) * 4..][..columnas * 4].fill(0);
                }
            } else if let Some(p) = previo {
                lienzo = p;
            }
        }
        Ok(Foto { cuadros, ancho: ancho as u32, alto: alto as u32, giro: 0.0, espejo: false, animacion: None })
    }
}

/// Mensaje que avisa a la ventana de un evento del video.
pub const WM_VIDEO: u32 = 0x8001;

#[implement(IMFMediaEngineNotify)]
struct Aviso {
    ventana: isize,
    serie: isize,
}

impl IMFMediaEngineNotify_Impl for Aviso_Impl {
    fn EventNotify(&self, evento: u32, _: usize, _: u32) -> Result<()> {
        // SAFETY: PostMessage es seguro desde cualquier hilo.
        unsafe { PostMessageW(Some(HWND(self.ventana as *mut _)), WM_VIDEO, WPARAM(evento as usize), LPARAM(self.serie)) }
    }
}

/// Media Foundation solo se arranca con el primer video o AVIF animado: las fotos no lo pagan.
fn iniciar_mf() {
    static INICIO: std::sync::Once = std::sync::Once::new();
    // SAFETY: inicialización única.
    INICIO.call_once(|| unsafe {
        let _ = MFStartup(MF_VERSION, MFSTARTUP_FULL);
    });
}

/// Decodifica una imagen en memoria (la carátula incrustada en un MP3) a BGRA premultiplicado.
fn imagen_memoria(datos: &[u8], maximo: u32) -> Option<(u32, u32, Vec<u8>)> {
    let wic = fabrica().ok()?;
    // SAFETY: `SHCreateMemStream` copia los bytes; objetos WIC locales.
    unsafe {
        let flujo = SHCreateMemStream(Some(datos))?;
        let dec = wic.CreateDecoderFromStream(&flujo, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let cuadro = principal(&dec).ok()?;
        pixeles(&wic, &cuadro.cast().ok()?, maximo).ok()
    }
}

pub struct Audio {
    pub titulo: String,
    pub artista: String,
    pub album: String,
    caratula: Option<(u32, u32, Vec<u8>)>,
    bmp: Option<ID2D1Bitmap1>,
}

pub struct Video {
    pub motor: IMFMediaEngineEx,
    cuadro: Option<(ID3D11Texture2D, ID2D1Bitmap1, u32, u32)>,
    ultimo: i64,
    /// Metadatos y carátula cuando el archivo es solo de sonido.
    pub audio: Option<Audio>,
    /// Distingue los avisos de este video de los del anterior.
    pub serie: isize,
}

impl Video {
    pub fn abrir(gfx: &Gfx, ventana: HWND, ruta: &Path, serie: isize, volumen: f64, silencio: bool) -> Result<Self> {
        let solo_audio = files::es_audio(ruta);
        let audio = solo_audio.then(|| {
            let mut d = crate::extras::datos_audio(ruta);
            if d.titulo.is_empty() && d.artista.is_empty() && d.album.is_empty() {
                [d.titulo, d.artista, d.album] = crate::acciones::audio_windows(ruta);
            }
            let caratula = d.caratula.as_deref().and_then(|b| imagen_memoria(b, 1024)).or_else(|| {
                (files::extension(ruta) == "wma").then(|| fabrica().ok()).flatten().and_then(|w| unsafe { miniatura_tamano(&w, ruta, 512).ok() })
            });
            Audio { titulo: d.titulo, artista: d.artista, album: d.album, caratula, bmp: None }
        });
        iniciar_mf();
        // SAFETY: objetos COM locales.
        unsafe {
            let mut atributos = None;
            MFCreateAttributes(&mut atributos, if solo_audio { 1 } else { 3 })?;
            let atributos = atributos.ok_or_else(Error::empty)?;
            let aviso: IMFMediaEngineNotify = Aviso { ventana: ventana.0 as isize, serie }.into();
            atributos.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &aviso)?;
            let marcas = if solo_audio {
                MF_MEDIA_ENGINE_AUDIOONLY.0 as u32
            } else {
                let (mut ficha, mut gestor) = (0, None);
                MFCreateDXGIDeviceManager(&mut ficha, &mut gestor)?;
                let gestor = gestor.ok_or_else(Error::empty)?;
                gestor.ResetDevice(&gfx.d3d, ficha)?;
                atributos.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &gestor)?;
                atributos.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
                0
            };
            let fabrica: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
            let motor: IMFMediaEngineEx = fabrica.CreateInstance(marcas, &atributos)?.cast()?;
            motor.SetVolume(volumen)?;
            motor.SetMuted(silencio)?;
            motor.SetAutoPlay(true)?;
            motor.SetSource(&BSTR::from(ruta.to_string_lossy().as_ref()))?;
            Ok(Self { motor, cuadro: None, ultimo: -1, audio, serie })
        }
    }

    pub fn es_audio(&self) -> bool {
        self.audio.is_some()
    }

    /// Al pasar a la tarjeta gráfica hay que volver a subir la carátula en el nuevo contexto.
    pub fn soltar_grafica(&mut self) {
        if let Some(a) = &mut self.audio {
            a.bmp = None;
        }
    }

    pub fn caratula(&mut self, gfx: &Gfx) -> Option<(ID2D1Bitmap1, u32, u32)> {
        let a = self.audio.as_mut()?;
        let (w, h, bgra) = a.caratula.as_ref()?;
        if a.bmp.is_none() {
            a.bmp = gfx.bitmap(*w, *h, bgra).ok();
        }
        Some((a.bmp.clone()?, *w, *h))
    }

    pub fn reproduciendo(&self) -> bool {
        // SAFETY: consultas al motor.
        unsafe { !self.motor.IsPaused().as_bool() && !self.motor.IsEnded().as_bool() }
    }

    pub fn medidas(&self) -> (u32, u32) {
        let (mut w, mut h) = (0, 0);
        // SAFETY: salidas locales.
        unsafe {
            let _ = self.motor.GetNativeVideoSize(Some(&mut w), Some(&mut h));
        }
        (w, h)
    }

    /// Para y avanza o retrocede un cuadro.
    pub fn paso(&self, adelante: bool) {
        if self.es_audio() {
            return;
        }
        // SAFETY: órdenes al motor.
        unsafe {
            let _ = self.motor.Pause();
            let _ = self.motor.FrameStep(adelante);
        }
    }

    pub fn hay_cuadro_nuevo(&mut self) -> bool {
        // SAFETY: consulta al motor.
        let t = unsafe { self.motor.OnVideoStreamTick() }.unwrap_or(0);
        let nuevo = t > 0 && t != self.ultimo;
        if nuevo {
            self.ultimo = t;
        }
        nuevo
    }

    /// El cuadro actual como imagen de Direct2D.
    pub fn cuadro(&mut self, gfx: &Gfx) -> Option<ID2D1Bitmap1> {
        let (w, h) = self.medidas();
        if w == 0 || h == 0 {
            return None;
        }
        // SAFETY: textura y bitmap propios, del tamaño del video.
        unsafe {
            if self.cuadro.as_ref().is_none_or(|c| (c.2, c.3) != (w, h)) {
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: w,
                    Height: h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                    ..Default::default()
                };
                let mut textura = None;
                gfx.d3d.CreateTexture2D(&desc, None, Some(&mut textura)).ok()?;
                let textura = textura?;
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                };
                let superficie: IDXGISurface = textura.cast().ok()?;
                let bmp = gfx.ctx.CreateBitmapFromDxgiSurface(&superficie, Some(&props)).ok()?;
                self.cuadro = Some((textura, bmp, w, h));
            }
            let (textura, bmp, ..) = self.cuadro.as_ref()?;
            let destino = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
            self.motor.TransferVideoFrame(textura, None, &destino, None).ok()?;
            Some(bmp.clone())
        }
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        // SAFETY: detiene el sonido y libera los hilos del motor.
        unsafe {
            let _ = self.motor.Shutdown();
        }
    }
}

pub const WM_MINIATURA: u32 = 0x8002;
pub type Miniatura = (PathBuf, u32, u32, Vec<u8>);

/// Pide al Explorador la miniatura (usa su misma caché, sirve para fotos, videos y audio con portada).
unsafe fn miniatura(wic: &IWICImagingFactory, ruta: &Path) -> Result<(u32, u32, Vec<u8>)> {
    unsafe { miniatura_tamano(wic, ruta, 256) }
}

unsafe fn miniatura_tamano(wic: &IWICImagingFactory, ruta: &Path, tope: u32) -> Result<(u32, u32, Vec<u8>)> {
    // SAFETY: objetos locales; el HBITMAP se libera siempre.
    unsafe {
        let lado = tope.min(512) as i32;
        let elemento: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(ruta), None)?;
        let hbm = elemento.GetImage(SIZE { cx: lado, cy: lado }, SIIGBF_BIGGERSIZEOK | SIIGBF_THUMBNAILONLY)?;
        let r = wic
            .CreateBitmapFromHBITMAP(hbm, HPALETTE::default(), WICBitmapIgnoreAlpha)
            .and_then(|b| pixeles(wic, &b.cast()?, tope));
        let _ = DeleteObject(hbm.into());
        r
    }
}

/// Hilo que genera miniaturas sin frenar la ventana.
pub fn hilo_miniaturas(ventana: HWND) -> (mpsc::Sender<PathBuf>, mpsc::Receiver<Miniatura>) {
    let (pedir, pedidos) = mpsc::channel::<PathBuf>();
    let (dar, hechas) = mpsc::channel();
    let ventana = ventana.0 as isize;
    std::thread::spawn(move || {
        // SAFETY: COM propio de este hilo.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let Ok(wic) = fabrica() else { return };
        for ruta in pedidos {
            // SAFETY: ver `miniatura`. Si falla queda el icono genérico.
            if let Ok((w, h, bgra)) = unsafe { miniatura(&wic, &ruta) } {
                if dar.send((ruta, w, h, bgra)).is_err() {
                    break;
                }
                // SAFETY: PostMessage es seguro desde cualquier hilo.
                unsafe {
                    let _ = PostMessageW(Some(HWND(ventana as *mut _)), WM_MINIATURA, WPARAM(0), LPARAM(0));
                }
            }
        }
    });
    (pedir, hechas)
}

#[cfg(test)]
mod tests {
    #[test]
    fn un_jxl_roto_no_tumba_nada() {
        let ruta = std::env::temp_dir().join("rustyviewer-roto.jxl");
        std::fs::write(&ruta, [0xff, 0x0a, 0x30, 0x54]).unwrap();
        assert!(super::jxl(&ruta).is_none());
        let _ = std::fs::remove_file(&ruta);
    }

    #[test]
    #[ignore = "necesita archivos de muestra en JXL_MUESTRAS"]
    fn muestras_jxl() {
        let dir = std::path::PathBuf::from(std::env::var("JXL_MUESTRAS").unwrap_or_default());
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| super::es_jxl(p)) {
            let t = std::time::Instant::now();
            let r = super::jxl(&f);
            println!("{} -> {:?} {} ms, primer punto {:?}", f.file_name().unwrap().to_string_lossy(), r.as_ref().map(|r| (r.0, r.1)), t.elapsed().as_millis(), r.as_ref().map(|r| &r.2[..4]));
            let referencia = f.with_file_name("ref.bgra");
            if f.ends_with("sin-perdida.jxl") && let (Some(r), Ok(bien)) = (r, std::fs::read(referencia)) {
                let peor = r.2.iter().zip(&bien).map(|(a, b)| a.abs_diff(*b)).max();
                println!("diferencia máxima con libjxl: {peor:?}, tamaños {} {}", r.2.len(), bien.len());
            }
        }
    }

    /// El decodificador rápido debe dar los mismos píxeles que el de Windows.
    #[test]
    fn el_png_rapido_da_lo_mismo_que_windows() {
        use super::*;
        // SAFETY: COM en el hilo de la prueba; objetos locales.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let wic = fabrica().unwrap();
            let (ancho, alto) = (67u32, 13u32);
            let formatos = [
                (GUID_WICPixelFormat32bppBGRA, 4),
                (GUID_WICPixelFormat24bppBGR, 3),
                (GUID_WICPixelFormat8bppGray, 1),
                (GUID_WICPixelFormat48bppRGB, 6),
                (GUID_WICPixelFormat64bppRGBA, 8),
                (GUID_WICPixelFormatBlackWhite, 0),
            ];
            for (n, (formato, por_punto)) in formatos.into_iter().enumerate() {
                let ruta = std::env::temp_dir().join(format!("rustyviewer-png-{n}-{}.png", std::process::id()));
                let paso = if por_punto == 0 { ancho.div_ceil(8) } else { ancho * por_punto };
                let datos: Vec<u8> = (0..paso * alto).map(|i| (i * 37 % 251) as u8).collect();
                {
                    let flujo = wic.CreateStream().unwrap();
                    flujo.InitializeFromFilename(&HSTRING::from(ruta.as_path()), GENERIC_WRITE.0).unwrap();
                    let cod = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()).unwrap();
                    cod.Initialize(&flujo, WICBitmapEncoderNoCache).unwrap();
                    let mut cuadro = None;
                    cod.CreateNewFrame(&mut cuadro, std::ptr::null_mut()).unwrap();
                    let cuadro = cuadro.unwrap();
                    cuadro.Initialize(None).unwrap();
                    cuadro.SetSize(ancho, alto).unwrap();
                    let mut pide = formato;
                    cuadro.SetPixelFormat(&mut pide).unwrap();
                    assert_eq!(pide, formato, "formato {n}");
                    cuadro.WritePixels(alto, paso, &datos).unwrap();
                    cuadro.Commit().unwrap();
                    cod.Commit().unwrap();
                }
                let dec = wic.CreateDecoderFromFilename(&HSTRING::from(ruta.as_path()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).unwrap();
                let de_windows = pixeles(&wic, &dec.GetFrame(0).unwrap().cast().unwrap(), LADO).unwrap();
                let rapido = png(&ruta).expect("zune-png no pudo");
                assert_eq!((rapido.0, rapido.1), (de_windows.0, de_windows.1), "formato {n}");
                // En 16 bits cada uno redondea a su manera: se admite una diferencia de 1.
                let peor = rapido.2.iter().zip(&de_windows.2).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                assert!(peor <= 1, "formato {n}: difiere en {peor}");
                drop(dec);
                let _ = std::fs::remove_file(ruta);
            }
        }
    }

    #[test]
    fn el_jpeg_progresivo_da_lo_mismo_que_windows() {
        use super::*;
        use jpeg_encoder::{ColorType, Encoder};
        // SAFETY: COM en el hilo de la prueba.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let carpeta = std::env::temp_dir().join(format!("rustyviewer-jpg-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).unwrap();
        let ruta = carpeta.join("prueba.jpg");
        let (ancho, alto) = (67u16, 45u16);
        for (tipo, canales) in [(ColorType::Rgb, 3), (ColorType::Luma, 1)] {
            let puntos: Vec<u8> = (0..ancho as usize * alto as usize * canales).map(|i| (i * 7 % 251) as u8).collect();
            for progresivo in [true, false] {
                let mut codificador = Encoder::new_file(&ruta, 90).unwrap();
                codificador.set_progressive(progresivo);
                codificador.encode(&puntos, ancho, alto, tipo).unwrap();
                let rapido = jpeg_progresivo(&ruta);
                assert_eq!(rapido.is_some(), progresivo && canales == 3, "{canales} canales");
                let Some(rapido) = rapido else { continue };
                let wic = fabrica().unwrap();
                // SAFETY: objetos WIC locales.
                let windows = unsafe {
                    let dec = wic.CreateDecoderFromFilename(&HSTRING::from(ruta.as_path()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).unwrap();
                    pixeles(&wic, &dec.GetFrame(0).unwrap().cast().unwrap(), LADO).unwrap()
                };
                assert_eq!((rapido.0, rapido.1), (windows.0, windows.1));
                let diferencia = rapido.2.iter().zip(&windows.2).map(|(a, b)| a.abs_diff(*b)).max();
                assert!(diferencia <= Some(2), "{canales} canales: diferencia {diferencia:?}");
            }
        }
        // Cortado justo tras la cabecera del cuadro y basura: que no reviente.
        for roto in [&[0xFF, 0xD8, 0xFF, 0xC2, 0, 17, 8, 0, 9, 0, 9, 3][..], &[0xFF, 0xD8, 0xFF, 0xE0, 0xFF, 0xFF], b"no soy un jpg"] {
            std::fs::write(&ruta, roto).unwrap();
            assert!(jpeg_progresivo(&ruta).is_none());
        }
        let _ = std::fs::remove_dir_all(&carpeta);
    }

    #[test]
    fn el_webp_rapido_da_lo_mismo_que_windows() {
        use super::*;
        // SAFETY: COM en el hilo de la prueba.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let ruta = std::env::temp_dir().join(format!("rustyviewer-{}.webp", std::process::id()));
        let (ancho, alto) = (67i32, 45i32);
        // Con transparencia, para comprobar que sale premultiplicado igual.
        let puntos: Vec<u8> = (0..(ancho * alto * 4) as usize).map(|i| (i * 7 % 251) as u8).collect();
        for sin_perdida in [true, false] {
            let mut salida = std::ptr::null_mut();
            // SAFETY: `puntos` mide ancho * alto * 4; la salida se copia y se libera aquí.
            let datos = unsafe {
                let n = if sin_perdida {
                    libwebp_sys::WebPEncodeLosslessRGBA(puntos.as_ptr(), ancho, alto, ancho * 4, &mut salida)
                } else {
                    libwebp_sys::WebPEncodeRGBA(puntos.as_ptr(), ancho, alto, ancho * 4, 80.0, &mut salida)
                };
                let copia = std::slice::from_raw_parts(salida, n).to_vec();
                libwebp_sys::WebPFree(salida.cast());
                copia
            };
            std::fs::write(&ruta, &datos).unwrap();
            let rapido = webp(&ruta).expect("libwebp no pudo");
            let wic = fabrica().unwrap();
            assert_eq!((rapido.0, rapido.1), (ancho as u32, alto as u32));
            // Windows Server (donde corre la publicación) no trae lector de WebP: ahí no hay con qué comparar.
            // SAFETY: objetos WIC locales.
            let dec = unsafe { wic.CreateDecoderFromFilename(&HSTRING::from(ruta.as_path()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand) };
            if let Ok(dec) = dec {
                // SAFETY: cuadro de un decodificador local.
                let windows = unsafe { pixeles(&wic, &dec.GetFrame(0).unwrap().cast().unwrap(), LADO).unwrap() };
                assert_eq!((rapido.0, rapido.1), (windows.0, windows.1));
                let diferencia = rapido.2.iter().zip(&windows.2).map(|(a, b)| a.abs_diff(*b)).max();
                assert!(diferencia <= Some(2), "sin pérdida {sin_perdida}: diferencia {diferencia:?}");
            }
            // Cortado y basura: que devuelva None sin reventar.
            for roto in [&datos[..datos.len() / 2], b"RIFF no soy un webp"] {
                std::fs::write(&ruta, roto).unwrap();
                assert!(webp(&ruta).is_none());
            }
        }
        let _ = std::fs::remove_file(&ruta);
    }

    #[test]
    fn un_png_roto_no_tumba_nada() {
        let ruta = std::env::temp_dir().join(format!("rustyviewer-roto-{}.png", std::process::id()));
        std::fs::write(&ruta, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x10").unwrap();
        assert!(super::png(&ruta).is_none());
        let _ = std::fs::remove_file(ruta);
    }

    #[test]
    fn guardar_encima_del_original_no_lo_destruye() {
        use windows::Win32::System::Com::*;
        // SAFETY: COM para el hilo de la prueba.
        unsafe { _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let ruta = std::env::temp_dir().join(format!("rustyviewer-prueba-{}.bmp", std::process::id()));
        // BMP de 4×4 y 24 bits.
        let mut bmp = vec![0u8; 54 + 48];
        bmp[..2].copy_from_slice(b"BM");
        for (i, v) in [(2, 102u32), (10, 54), (14, 40), (18, 4), (22, 4), (26, 1 | 24 << 16), (34, 48)] {
            bmp[i..i + 4].copy_from_slice(&v.to_le_bytes());
        }
        std::fs::write(&ruta, &bmp).unwrap();
        super::guardar_recorte(&ruta, &ruta, 0.0, false, [0.0, 0.0, 0.5, 0.5]).unwrap();
        let nuevo = std::fs::read(&ruta).unwrap();
        assert_eq!(nuevo[18..26], [2, 0, 0, 0, 2, 0, 0, 0]);
        // Un origen ilegible no toca el destino.
        let roto = ruta.with_extension("roto");
        std::fs::write(&roto, b"nada").unwrap();
        assert!(super::guardar_recorte(&roto, &ruta, 0.0, false, [0.0, 0.0, 1.0, 1.0]).is_err());
        assert_eq!(std::fs::read(&ruta).unwrap(), nuevo);
        _ = (std::fs::remove_file(&ruta), std::fs::remove_file(&roto));
    }

    /// Compara con las muestras: un cuadrado que avanza 20 px por cuadro sobre fondo azul.
    #[test]
    #[ignore = "necesita las extensiones WebP y AV1 de Windows"]
    fn webp_y_avif_animados_dan_todos_los_cuadros_y_repiten() {
        use windows::Win32::System::Com::*;
        // SAFETY: COM para el hilo de la prueba.
        unsafe { _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let webp = super::Animacion::webp(&super::fabrica().unwrap(), include_bytes!("../assets/pruebas/animada.webp")).unwrap();
        let avif = super::Animacion::avif(include_bytes!("../assets/pruebas/animada.avif").to_vec(), 159, 95).unwrap();
        for (mut a, medidas) in [(webp, (160, 96)), (avif, (159, 95))] {
            for i in (0..6).chain(0..6) {
                let (w, h, bgra, ms) = a.siguiente(4096).unwrap();
                assert_eq!((w, h, ms), (medidas.0, medidas.1, 50 * (i as u32 + 1)));
                // La fila 33 distingue también una imagen del revés.
                for j in 0..6 {
                    let p = &bgra[(33 * w as usize + 20 + j * 20) * 4..][..4];
                    assert_eq!(p[0] < 100, i == j, "cuadro {i}, cuadrado {j}: {p:?}");
                    assert_eq!(p[3], 255);
                }
            }
        }
    }

    #[test]
    fn la_secuencia_avif_queda_como_video() {
        let original = include_bytes!("../assets/pruebas/animada.avif");
        assert!(super::es_secuencia(original));
        assert!(!super::es_secuencia(b"\0\0\0\x14ftypavif\0\0\0\0mif1avis"));
        let mut b = original.to_vec();
        super::preparar_avif(&mut b, 0);
        let hay = |b: &[u8], que: &[u8]| b.windows(que.len()).any(|v| v == que);
        assert!(hay(original, &[255; 8]) && !hay(&b, &[255; 8]));
        assert!(!hay(original, b"vide") && hay(&b, b"vide"));
        // Cortado por cualquier sitio, no se sale.
        for n in 0..original.len() {
            super::es_secuencia(&original[..n]);
            super::preparar_avif(&mut original[..n].to_vec(), 0);
        }
    }

    #[test]
    fn un_avif_con_cajas_sin_fin_no_desborda_la_pila() {
        const N: u32 = 200_000;
        let mut b: Vec<u8> = (0..N).flat_map(|i| [((N - i) * 8).to_be_bytes(), *b"moov"].concat()).collect();
        super::preparar_avif(&mut b, 0);
    }

    #[test]
    fn un_cuadro_fuera_del_lienzo_no_se_sale() {
        assert_eq!(super::recorte(100, 2, 4), (4, 0));
        assert_eq!(super::recorte(3, 2, 4), (3, 1));
    }

    #[test]
    fn convertir_cambia_formato_tamano_y_postura() {
        // SAFETY: WIC necesita COM en este hilo.
        unsafe { _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let dir = std::env::temp_dir().join("rustyviewer-convertir");
        std::fs::create_dir_all(&dir).unwrap();
        let origen = dir.join("o.png");
        super::guardar_pixeles(&origen, 8, 4, &[200u8; 8 * 4 * 4]).unwrap();
        for ext in ["jpg", "png", "webp", "bmp", "tif"] {
            let destino = dir.join(format!("d.{ext}"));
            // Reducida a la mitad y tumbada.
            super::convertir(&origen, &destino, Some((90.0, true)), 2).unwrap();
            // Windows Server (donde corre la publicación) no trae lector de WebP.
            let (w, h, _) = match ext {
                "webp" => super::webp(&destino).unwrap(),
                _ => super::pixeles_girados(&destino, 0.0, false).unwrap(),
            };
            assert_eq!((ext, w, h), (ext, 2, 4));
        }
        assert!(super::convertir(&dir.join("no.png"), &dir.join("x.jpg"), None, 0).is_err());
        assert!(!dir.join("x.jpg").exists() && !dir.join("x.jpg.tmp").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn la_caratula_del_mp3_se_decodifica_en_memoria() {
        unsafe { _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let png = std::env::temp_dir().join(format!("rustyviewer-caratula-{}.png", std::process::id()));
        super::guardar_pixeles(&png, 12, 8, &[180u8; 12 * 8 * 4]).unwrap();
        let bytes = std::fs::read(&png).unwrap();
        let _ = std::fs::remove_file(&png);
        let (w, h, bgra) = super::imagen_memoria(&bytes, 1024).unwrap();
        assert_eq!((w, h, bgra.len()), (12, 8, 12 * 8 * 4));
        assert!(super::imagen_memoria(b"no es imagen", 1024).is_none());
    }
}
