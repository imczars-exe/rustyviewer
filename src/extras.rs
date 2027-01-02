//! Lectores y cuentas de las funciones que no hacen falta para arrancar: portapapeles, papelera…

use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

fn u32_en(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// Un DIB del portapapeles como archivo BMP: basta con ponerle la cabecera delante.
pub fn bmp_de_dib(dib: &[u8]) -> Option<Vec<u8>> {
    let cabecera = u32_en(dib, 0).filter(|&c| c >= 40)?;
    let bits = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?);
    let colores = match u32_en(dib, 32)? {
        0 if bits <= 8 => 1 << bits,
        n => n,
    };
    let mascaras = if u32_en(dib, 16)? == 3 && cabecera == 40 { 12 } else { 0 };
    let total = u32::try_from(14 + dib.len()).ok()?;
    let datos = colores.checked_mul(4)?.checked_add(14 + mascaras)?.checked_add(cabecera).filter(|&d| d <= total)?;
    let mut v = Vec::with_capacity(total as usize);
    v.extend(b"BM");
    v.extend(total.to_le_bytes());
    v.extend([0; 4]);
    v.extend(datos.to_le_bytes());
    v.extend(dib);
    Some(v)
}

/// Texto de un archivo de subtítulos: UTF-8, UTF-16 con marca o, si no, el de Windows occidental.
fn texto_de(b: &[u8]) -> String {
    if let Some(resto) = b.strip_prefix(&[0xFF, 0xFE]) {
        let letras: Vec<u16> = resto.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&letras);
    }
    let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b);
    // shortcut: sin UTF-8 se lee como Latin-1; otras páginas de códigos (coreano, cirílico) saldrían mal.
    std::str::from_utf8(b).map_or_else(|_| b.iter().map(|&c| c as char).collect(), str::to_string)
}

/// "00:01:02,500" (SRT) o "01:02.500" (VTT), en segundos.
fn instante(s: &str) -> Option<f64> {
    s.trim().replace(',', ".").split(':').try_fold(0.0, |t, p| Some(t * 60.0 + p.parse::<f64>().ok()?))
}

/// Un subtítulo: desde cuándo, hasta cuándo y qué dice.
pub type Subtitulo = (f64, f64, String);

/// Lee SRT o VTT. Las etiquetas de estilo se quitan.
pub fn subtitulos(bytes: &[u8]) -> Vec<Subtitulo> {
    let texto = texto_de(bytes).replace('\r', "");
    let mut todos = Vec::new();
    for bloque in texto.split("\n\n") {
        let mut lineas = bloque.lines().skip_while(|l| !l.contains("-->"));
        let Some((de, a)) = lineas.next().and_then(|l| l.split_once("-->")) else { continue };
        let (Some(de), Some(a)) = (instante(de), a.split_whitespace().next().and_then(instante)) else { continue };
        let mut dice = String::new();
        let mut etiqueta = false;
        for c in lineas.collect::<Vec<_>>().join("\n").chars() {
            match c {
                '<' | '{' => etiqueta = true,
                '>' | '}' if etiqueta => etiqueta = false,
                _ if !etiqueta => dice.push(c),
                _ => {}
            }
        }
        if !dice.trim().is_empty() {
            todos.push((de, a, dice.trim().to_string()));
        }
    }
    todos
}

/// Los subtítulos o letras que acompañan a un video o audio: mismo nombre, `.srt`, `.vtt` o `.lrc`.
pub fn subtitulos_de(medio: &Path) -> Vec<Subtitulo> {
    if let Some(b) = ["srt", "vtt"].iter().find_map(|e| std::fs::read(medio.with_extension(e)).ok()) {
        return subtitulos(&b);
    }
    std::fs::read(medio.with_extension("lrc")).ok().map(|b| letras_lrc(&b)).unwrap_or_default()
}

/// Letras sincronizadas LRC: `[mm:ss.xx] verso`. Una línea vacía corta la anterior.
pub fn letras_lrc(bytes: &[u8]) -> Vec<Subtitulo> {
    let mut marcas = Vec::new();
    for linea in texto_de(bytes).lines() {
        let mut resto = linea.trim();
        let mut tiempos = Vec::new();
        while let Some(dentro) = resto.strip_prefix('[').and_then(|r| r.split_once(']')) {
            let Some((m, s)) = dentro.0.split_once(':') else { break };
            let (Ok(m), Ok(s)) = (m.trim().parse::<u32>(), s.trim().replace(',', ".").parse::<f64>()) else { break };
            if !(0.0..60.0).contains(&s) {
                break;
            }
            tiempos.push(m as f64 * 60.0 + s);
            resto = dentro.1;
        }
        let dicho = resto.trim();
        for t in tiempos {
            marcas.push((t, dicho.to_string()));
        }
    }
    marcas.sort_by(|a, b| a.0.total_cmp(&b.0));
    marcas
        .iter()
        .enumerate()
        .filter(|(_, (_, d))| !d.is_empty())
        .filter_map(|(i, (de, d))| {
            let a = marcas.get(i + 1).map_or(de + 6.0, |m| m.0);
            (a > *de).then(|| (*de, a, d.clone()))
        })
        .collect()
}

/// Metadatos y carátula incrustada de un archivo de audio (ID3v2 o ID3v1).
#[derive(Default, Debug, PartialEq)]
pub struct DatosAudio {
    pub titulo: String,
    pub artista: String,
    pub album: String,
    pub caratula: Option<Vec<u8>>,
}

fn sin_sinc(b: &[u8]) -> Option<usize> {
    let &[a, b, c, d] = b else { return None };
    ((a | b | c | d) < 128).then(|| ((a as usize) << 21) | ((b as usize) << 14) | ((c as usize) << 7) | d as usize)
}

fn quitar_sinc(b: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        v.push(b[i]);
        i += if b[i] == 0xFF && b.get(i + 1) == Some(&0) { 2 } else { 1 };
    }
    v
}

fn texto_id3(datos: &[u8]) -> String {
    let Some((&cod, r)) = datos.split_first() else { return String::new() };
    let bruto = match cod {
        0 => r.iter().map(|&c| c as char).collect::<String>(),
        1 => {
            let (le, r) = match r {
                [0xFE, 0xFF, resto @ ..] => (false, resto),
                [0xFF, 0xFE, resto @ ..] => (true, resto),
                _ => (true, r),
            };
            let u: Vec<u16> = r.chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
            String::from_utf16_lossy(&u)
        }
        2 => {
            let u: Vec<u16> = r.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&u)
        }
        3 => String::from_utf8_lossy(r).into_owned(),
        _ => return String::new(),
    };
    bruto.split('\0').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")
}

fn imagen_id3(datos: &[u8], v22: bool) -> Option<(u8, Vec<u8>)> {
    let (&cod, mut r) = datos.split_first()?;
    if v22 {
        if r.get(..3)? == b"-->" {
            return None;
        }
        r = r.get(3..)?;
    } else {
        let fin = r.iter().position(|&b| b == 0)?;
        if &r[..fin] == b"-->" {
            return None;
        }
        r = r.get(fin + 1..)?;
    }
    let (&tipo, r) = r.split_first()?;
    let img = if matches!(cod, 1 | 2) {
        let fin = r.chunks_exact(2).position(|c| c == [0, 0])?;
        r.get((fin + 1) * 2..)?
    } else {
        let fin = r.iter().position(|&b| b == 0)?;
        r.get(fin + 1..)?
    };
    (!img.is_empty()).then(|| (tipo, img.to_vec()))
}

/// Lee las etiquetas ID3v2 de `cabecera` (lo que empieza por `"ID3"`).
pub fn id3v2(cabecera: &[u8]) -> Option<DatosAudio> {
    let cab = cabecera.get(..10)?;
    if &cab[..3] != b"ID3" || !matches!(cab[3], 2..=4) {
        return None;
    }
    let (ver, marcas, largo) = (cab[3], cab[5], sin_sinc(&cab[6..10])?);
    let crudo = cabecera.get(10..10 + largo.min(cabecera.len() - 10))?;
    let desinc;
    let mut cuerpo = if ver < 4 && marcas & 0x80 != 0 {
        desinc = quitar_sinc(crudo);
        desinc.as_slice()
    } else {
        crudo
    };
    if marcas & 0x40 != 0 {
        let salto = if ver == 4 { sin_sinc(cuerpo.get(..4)?)? } else { 4usize.checked_add(be(cuerpo, 0, 4)?)? };
        cuerpo = cuerpo.get(salto..)?;
    }
    let mut out = DatosAudio::default();
    let mut mejor_tipo = u8::MAX;
    let mut i = 0;
    while cuerpo.get(i).is_some_and(|&b| b != 0) {
        let (id, tam, f1, cabeza) = if ver == 2 {
            let Some(tam) = be(cuerpo, i + 3, 3) else { break };
            (cuerpo.get(i..i + 3)?, tam, 0u8, 6usize)
        } else {
            let Some(h) = cuerpo.get(i..i + 10) else { break };
            let tam = if ver == 4 { sin_sinc(&h[4..8]).or_else(|| be(h, 4, 4)) } else { be(h, 4, 4) };
            let Some(tam) = tam else { break };
            (&h[..4], tam, h[9], 10usize)
        };
        let Some(mut marco) = cuerpo.get(i + cabeza..i.checked_add(cabeza)?.checked_add(tam)?) else { break };
        i += cabeza + tam;
        if (ver == 3 && f1 & 0xC0 != 0) || (ver == 4 && f1 & 0x0C != 0) {
            continue;
        }
        let extra = usize::from((ver == 3 && f1 & 0x20 != 0) || (ver == 4 && f1 & 0x40 != 0))
            + if ver == 4 && f1 & 0x01 != 0 { 4 } else { 0 };
        let Some(resto) = marco.get(extra..) else { continue };
        marco = resto;
        let propio;
        if ver == 4 && (marcas & 0x80 != 0 || f1 & 0x02 != 0) {
            propio = quitar_sinc(marco);
            marco = &propio;
        }
        match id {
            b"TIT2" | b"TT2" if out.titulo.is_empty() => out.titulo = texto_id3(marco),
            b"TPE1" | b"TP1" if out.artista.is_empty() => out.artista = texto_id3(marco),
            b"TALB" | b"TAL" if out.album.is_empty() => out.album = texto_id3(marco),
            b"APIC" | b"PIC" if mejor_tipo != 3 => {
                if let Some((tipo, img)) = imagen_id3(marco, ver == 2)
                    && (out.caratula.is_none() || tipo == 3)
                {
                    mejor_tipo = tipo;
                    out.caratula = Some(img);
                }
            }
            _ => {}
        }
    }
    Some(out)
}

/// Lee solo las etiquetas y la carátula del contenedor (ID3, FLAC, Ogg/Opus, M4A o WAV), sin cargar el audio entero.
pub fn datos_audio(ruta: &Path) -> DatosAudio {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(ruta) else { return DatosAudio::default() };
    let mut cab = [0u8; 12];
    let n = f.read(&mut cab).unwrap_or(0);
    if n < 4 {
        return DatosAudio::default();
    }
    let mut out = DatosAudio::default();
    let mut tras_id3 = 0u64;
    if n >= 10 && &cab[..3] == b"ID3" && let Some(largo) = sin_sinc(&cab[6..10]) {
        let tope = largo.min(16 << 20);
        let _ = f.seek(SeekFrom::Start(0));
        let mut todo = Vec::with_capacity(10 + tope);
        let _ = (&mut f).take((10 + tope) as u64).read_to_end(&mut todo);
        out = id3v2(&todo).unwrap_or_default();
        tras_id3 = 10 + largo as u64;
        let _ = f.seek(SeekFrom::Start(tras_id3));
        let m = f.read(&mut cab).unwrap_or(0);
        if m < 4 {
            cab = [0; 12];
        }
    }
    if &cab[..4] == b"fLaC" {
        let _ = f.seek(SeekFrom::Start(tras_id3 + 4));
        flac_de(&mut f, &mut out);
        return out;
    }
    if tras_id3 == 0 {
        if &cab[..4] == b"OggS" {
            let _ = f.seek(SeekFrom::Start(0));
            ogg_de(&mut f, &mut out);
            return out;
        }
        if n >= 12 && &cab[..4] == b"RIFF" && &cab[8..12] == b"WAVE" {
            let _ = f.seek(SeekFrom::Start(12));
            wav_de(&mut f, &mut out);
            return out;
        }
        if n >= 8 && &cab[4..8] == b"ftyp" {
            if let Ok(fin) = f.metadata().map(|m| m.len()) {
                let _ = f.seek(SeekFrom::Start(0));
                m4a_de(&mut f, fin, 0, &mut out);
            }
            return out;
        }
    }
    if out.titulo.is_empty() && out.artista.is_empty() && out.album.is_empty() {
        let mut cola = [0u8; 128];
        if f.seek(SeekFrom::End(-128)).is_ok() && f.read_exact(&mut cola).is_ok() && &cola[..3] == b"TAG" {
            let campo = |r: &[u8]| texto_de(r).trim_matches(['\0', ' ']).trim().to_string();
            out.titulo = campo(&cola[3..33]);
            out.artista = campo(&cola[33..63]);
            out.album = campo(&cola[63..93]);
        }
    }
    out
}

fn de_base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut buf, mut bits) = (0u32, 0u8);
    for b in s.bytes().filter(|b| !b.is_ascii_whitespace()) {
        if b == b'=' {
            break;
        }
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buf = (buf << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

/// Bloque `PICTURE` de FLAC (también usado dentro de `METADATA_BLOCK_PICTURE` en Ogg y Opus).
pub fn imagen_flac(b: &[u8]) -> Option<(u8, Vec<u8>)> {
    let tipo = be(b, 0, 4)? as u8;
    let l_mime = be(b, 4, 4)?;
    if b.get(8..8usize.checked_add(l_mime)?)? == b"-->" {
        return None;
    }
    let i = 8usize.checked_add(l_mime)?;
    let l_desc = be(b, i, 4)?;
    let i = i.checked_add(4)?.checked_add(l_desc)?.checked_add(16)?;
    let l_img = be(b, i, 4)?;
    let img = b.get(i.checked_add(4)?..i.checked_add(4)?.checked_add(l_img)?)?;
    (!img.is_empty()).then(|| (tipo, img.to_vec()))
}

/// Comentarios Vorbis (FLAC, Ogg Vorbis y Opus): pares `CLAVE=valor` en UTF-8.
pub fn comentario_vorbis(b: &[u8], out: &mut DatosAudio, mejor_tipo: &mut u8) {
    let Some(vendedor) = u32_en(b, 0).map(|n| n as usize) else { return };
    let Some(mut i) = 4usize.checked_add(vendedor) else { return };
    let Some(cuantos) = u32_en(b, i).map(|n| n as usize) else { return };
    i += 4;
    for _ in 0..cuantos {
        let Some(tam) = u32_en(b, i).map(|n| n as usize) else { break };
        let Some(fin) = i.checked_add(4).and_then(|p| p.checked_add(tam)) else { break };
        let Some(campo) = b.get(i + 4..fin) else { break };
        i = fin;
        let Ok(s) = std::str::from_utf8(campo) else { continue };
        let Some((k, v)) = s.split_once('=') else { continue };
        let v = v.trim();
        if v.is_empty() {
            continue;
        }
        if k.eq_ignore_ascii_case("TITLE") && out.titulo.is_empty() {
            out.titulo = v.to_string();
        } else if k.eq_ignore_ascii_case("ARTIST") && out.artista.is_empty() {
            out.artista = v.to_string();
        } else if k.eq_ignore_ascii_case("ALBUM") && out.album.is_empty() {
            out.album = v.to_string();
        } else if k.eq_ignore_ascii_case("METADATA_BLOCK_PICTURE")
            && *mejor_tipo != 3
            && let Some(crudo) = de_base64(v)
            && let Some((tipo, img)) = imagen_flac(&crudo)
            && (out.caratula.is_none() || tipo == 3)
        {
            *mejor_tipo = tipo;
            out.caratula = Some(img);
        }
    }
}

fn flac_de(f: &mut std::fs::File, out: &mut DatosAudio) {
    use std::io::{Read, Seek, SeekFrom};
    let mut mejor = if out.caratula.is_some() { 3 } else { u8::MAX };
    let mut cab = [0u8; 4];
    while f.read_exact(&mut cab).is_ok() {
        let (ultimo, tipo) = (cab[0] & 0x80 != 0, cab[0] & 0x7F);
        if tipo == 127 {
            break;
        }
        let Some(tam) = be(&cab, 1, 3) else { break };
        if matches!(tipo, 4 | 6) && tam <= 16 << 20 {
            let mut bloque = vec![0u8; tam];
            if f.read_exact(&mut bloque).is_err() {
                break;
            }
            if tipo == 4 {
                comentario_vorbis(&bloque, out, &mut mejor);
            } else if mejor != 3
                && let Some((t, img)) = imagen_flac(&bloque)
                && (out.caratula.is_none() || t == 3)
            {
                mejor = t;
                out.caratula = Some(img);
            }
        } else if f.seek(SeekFrom::Current(tam as i64)).is_err() {
            break;
        }
        if ultimo {
            break;
        }
    }
}

fn ogg_de(f: &mut std::fs::File, out: &mut DatosAudio) {
    use std::io::Read;
    let mut paquete = Vec::new();
    let mut completos = 0u8;
    let mut mejor = u8::MAX;
    for _ in 0..4096 {
        let mut cab = [0u8; 27];
        if f.read_exact(&mut cab).is_err() || &cab[..4] != b"OggS" {
            break;
        }
        let mut segs = vec![0u8; cab[26] as usize];
        if f.read_exact(&mut segs).is_err() {
            break;
        }
        let total: usize = segs.iter().map(|&s| s as usize).sum();
        let mut datos = vec![0u8; total];
        if f.read_exact(&mut datos).is_err() {
            break;
        }
        let mut pos = 0;
        for s in segs {
            let n = s as usize;
            if paquete.len() + n <= 16 << 20 {
                paquete.extend_from_slice(&datos[pos..pos + n]);
            }
            pos += n;
            if s < 255 {
                completos += 1;
                if let Some(cuerpo) = paquete.strip_prefix(b"\x03vorbis").or_else(|| paquete.strip_prefix(b"OpusTags")) {
                    comentario_vorbis(cuerpo, out, &mut mejor);
                    return;
                }
                paquete.clear();
                if completos >= 2 {
                    return;
                }
            }
        }
    }
}

fn wav_de(f: &mut std::fs::File, out: &mut DatosAudio) {
    use std::io::{Read, Seek, SeekFrom};
    let mut cab = [0u8; 8];
    while f.read_exact(&mut cab).is_ok() {
        let tam = u32::from_le_bytes([cab[4], cab[5], cab[6], cab[7]]) as usize;
        let paso = ((tam as i64) + 1) & !1;
        if &cab[..4] == b"LIST" && (4..=1 << 20).contains(&tam) {
            let mut b = vec![0u8; tam];
            if f.read_exact(&mut b).is_err() {
                break;
            }
            if tam % 2 == 1 {
                let _ = f.seek(SeekFrom::Current(1));
            }
            if b.starts_with(b"INFO") {
                let mut i = 4;
                while let Some(sub) = b.get(i..i + 8) {
                    let n = u32::from_le_bytes([sub[4], sub[5], sub[6], sub[7]]) as usize;
                    let Some(val) = b.get(i + 8..i.checked_add(8).and_then(|p| p.checked_add(n)).unwrap_or(usize::MAX)) else { break };
                    let texto = texto_de(val).trim_matches(['\0', ' ']).trim().to_string();
                    if !texto.is_empty() {
                        match &sub[..4] {
                            b"INAM" if out.titulo.is_empty() => out.titulo = texto,
                            b"IART" if out.artista.is_empty() => out.artista = texto,
                            b"IPRD" if out.album.is_empty() => out.album = texto,
                            _ => {}
                        }
                    }
                    i += 8 + ((n + 1) & !1);
                }
            }
        } else if cab[..4].eq_ignore_ascii_case(b"id3 ") && tam <= 16 << 20 {
            let mut b = vec![0u8; tam];
            if f.read_exact(&mut b).is_err() {
                break;
            }
            if tam % 2 == 1 {
                let _ = f.seek(SeekFrom::Current(1));
            }
            if let Some(id3) = id3v2(&b) {
                if out.titulo.is_empty() {
                    out.titulo = id3.titulo;
                }
                if out.artista.is_empty() {
                    out.artista = id3.artista;
                }
                if out.album.is_empty() {
                    out.album = id3.album;
                }
                if out.caratula.is_none() {
                    out.caratula = id3.caratula;
                }
            }
        } else if f.seek(SeekFrom::Current(paso)).is_err() {
            break;
        }
    }
}

/// Lee las cajas `moov > udta > meta > ilst` de un M4A, saltando `mdat` sin leer el audio.
pub fn ilst_m4a(mut b: &[u8], out: &mut DatosAudio) {
    while b.len() >= 8 {
        let largo = be(b, 0, 4).unwrap_or(0);
        if largo < 8 || largo > b.len() {
            break;
        }
        let (id, mut dentro) = (&b[4..8], &b[8..largo]);
        b = &b[largo..];
        while dentro.len() >= 16 {
            let dl = be(dentro, 0, 4).unwrap_or(0);
            if dl < 16 || dl > dentro.len() {
                break;
            }
            if &dentro[4..8] == b"data" {
                let val = &dentro[16..dl];
                let texto = || String::from_utf8_lossy(val).trim().to_string();
                match id {
                    b"\xA9nam" if out.titulo.is_empty() => out.titulo = texto(),
                    b"\xA9ART" => out.artista = texto(),
                    b"aART" if out.artista.is_empty() => out.artista = texto(),
                    b"\xA9alb" if out.album.is_empty() => out.album = texto(),
                    b"covr" if out.caratula.is_none() && !val.is_empty() => out.caratula = Some(val.to_vec()),
                    _ => {}
                }
                break;
            }
            dentro = &dentro[dl..];
        }
    }
}

fn m4a_de(f: &mut std::fs::File, fin: u64, nivel: u8, out: &mut DatosAudio) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    while let Ok(pos) = f.stream_position() {
        if pos + 8 > fin {
            break;
        }
        let mut cab = [0u8; 8];
        if f.read_exact(&mut cab).is_err() {
            break;
        }
        let (cabeza, largo) = match u32::from_be_bytes([cab[0], cab[1], cab[2], cab[3]]) as u64 {
            0 => (8u64, fin - pos),
            1 => {
                let mut ext = [0u8; 8];
                if f.read_exact(&mut ext).is_err() {
                    break;
                }
                (16u64, u64::from_be_bytes(ext))
            }
            n => (8u64, n),
        };
        let Some(fin_caja) = pos.checked_add(largo).filter(|&x| largo >= cabeza && x <= fin) else { break };
        let cuerpo = largo - cabeza;
        match &cab[4..8] {
            b"moov" | b"udta" if nivel < 4 => {
                if m4a_de(f, fin_caja, nivel + 1, out) {
                    return true;
                }
            }
            b"meta" if nivel < 4 && cuerpo >= 4 => {
                if f.seek(SeekFrom::Current(4)).is_ok() && m4a_de(f, fin_caja, nivel + 1, out) {
                    return true;
                }
            }
            b"ilst" if cuerpo <= 16 << 20 => {
                let mut b = vec![0u8; cuerpo as usize];
                if f.read_exact(&mut b).is_ok() {
                    ilst_m4a(&b, out);
                }
                return true;
            }
            _ => {}
        }
        if f.seek(SeekFrom::Start(fin_caja)).is_err() {
            break;
        }
    }
    false
}

/// Ancho y alto que declara un SVG: `width`/`height` en puntos o, si faltan, su `viewBox`.
pub fn medidas_svg(svg: &str) -> Option<(f32, f32)> {
    let inicio = svg.find("<svg")?;
    let raiz = &svg[inicio..inicio + svg[inicio..].find('>')?];
    let atributo = |nombre: &str| {
        raiz.match_indices(nombre).filter(|&(i, _)| raiz[..i].ends_with(char::is_whitespace)).find_map(|(i, _)| {
            let resto = raiz[i + nombre.len()..].trim_start().strip_prefix('=')?.trim_start();
            let comilla = resto.chars().next().filter(|&c| c == '"' || c == '\'')?;
            resto[1..].split(comilla).next()
        })
    };
    let numero = |n: &str| atributo(n).and_then(|v| v.trim().trim_end_matches("px").parse::<f32>().ok()).filter(|&v| v > 0.0);
    numero("width").zip(numero("height")).or_else(|| {
        let v: Vec<f32> = atributo("viewBox")?.split([' ', ',']).filter_map(|p| p.parse().ok()).collect();
        (v.len() == 4 && v[2] > 0.0 && v[3] > 0.0).then(|| (v[2], v[3]))
    })
}

fn be(b: &[u8], i: usize, n: usize) -> Option<usize> {
    b.get(i..i.checked_add(n)?)?.iter().try_fold(0usize, |t, &x| t.checked_mul(256)?.checked_add(x as usize))
}

/// Ancho y alto de un PSD o PSB, con solo su cabecera.
pub fn medidas_psd(d: &[u8]) -> Option<(u32, u32)> {
    d.starts_with(b"8BPS").then_some(())?;
    Some((be(d, 18, 4)? as u32, be(d, 14, 4)? as u32))
}

/// La imagen ya compuesta que Photoshop guarda al final del archivo, en BGRA.
// shortcut: RGB, gris y CMYK de 8 o 16 bits, sin transparencia; otros modos no se abren.
pub fn psd(d: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let (ancho, alto) = medidas_psd(d)?;
    let (version, canales, bits, modo) = (be(d, 4, 2)?, be(d, 12, 2)?, be(d, 22, 2)?, be(d, 24, 2)?);
    let usados = match modo {
        1 => 1,
        3 => 3,
        4 => 4,
        _ => return None,
    };
    if !matches!(version, 1 | 2) || !matches!(bits, 8 | 16) || canales < usados || ancho == 0 || alto == 0 || ancho.max(alto) > 16384 {
        return None;
    }
    let (w, h) = (ancho as usize, alto as usize);
    // Datos de color, recursos y capas: se saltan.
    let mut i = 26usize;
    for largo in [4, 4, if version == 2 { 8 } else { 4 }] {
        i = i.checked_add(largo)?.checked_add(be(d, i, largo)?)?;
    }
    let compresion = be(d, i, 2)?;
    i += 2;
    let fila = w * bits / 8;
    let cuenta = if version == 2 { 4 } else { 2 };
    let mut tabla = i;
    if compresion == 1 {
        i = i.checked_add(canales.checked_mul(h)?.checked_mul(cuenta)?)?;
    } else if compresion != 0 {
        return None;
    }
    let mut salida = vec![255u8; w * h * 4];
    let mut linea = vec![0u8; fila];
    for canal in 0..usados {
        for y in 0..h {
            if compresion == 0 {
                linea.copy_from_slice(d.get(i..i.checked_add(fila)?)?);
                i += fila;
            } else {
                // PackBits: repeticiones y tramos literales.
                let largo = be(d, tabla, cuenta)?;
                tabla += cuenta;
                let mut datos = d.get(i..i.checked_add(largo)?)?.iter().copied();
                i += largo;
                let mut x = 0;
                while x < fila {
                    let n = datos.next()? as i8;
                    if n >= 0 {
                        for _ in 0..=n {
                            *linea.get_mut(x)? = datos.next()?;
                            x += 1;
                        }
                    } else if n != -128 {
                        let v = datos.next()?;
                        let fin = x + 1 - n as isize as usize;
                        let fin = fin.min(fila);
                        linea.get_mut(x..fin)?.fill(v);
                        x = fin;
                    }
                }
            }
            // De 16 bits basta el byte alto.
            for x in 0..w {
                let v = linea[x * bits / 8];
                let p = &mut salida[(y * w + x) * 4..][..4];
                match (modo, canal) {
                    (1, _) => p[..3].fill(v),
                    (3, c) => p[2 - c] = v,
                    // CMYK va invertido: 255 es sin tinta.
                    (_, 3) => p[..3].iter_mut().for_each(|c| *c = (*c as u16 * v as u16 / 255) as u8),
                    (_, c) => p[2 - c] = v,
                }
            }
        }
    }
    Some((ancho, alto, salida))
}

/// Ruta original apuntada en un `$I` de la papelera (formato de Windows 10 en adelante).
fn original_de_papelera(i: &[u8]) -> Option<PathBuf> {
    if u32_en(i, 0)? != 2 {
        return None;
    }
    let largo = u32_en(i, 24)? as usize;
    let texto = i.get(28..28usize.checked_add(largo.checked_mul(2)?)?)?;
    let letras: Vec<u16> = texto.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    Some(PathBuf::from(String::from_utf16(&letras).ok()?))
}

/// Saca de la papelera lo último que se borró de `original`. Nunca pisa un archivo.
pub fn restaurar(original: &Path) -> bool {
    let Some(raiz) = original.ancestors().last() else { return false };
    let buscado = original.to_string_lossy().to_lowercase();
    let reciente = std::fs::read_dir(raiz.join("$Recycle.Bin"))
        .into_iter()
        .flatten()
        .flatten()
        // Las papeleras de otros usuarios no se pueden leer.
        .filter_map(|u| std::fs::read_dir(u.path()).ok())
        .flat_map(|d| d.flatten())
        .filter(|e| e.file_name().to_string_lossy().starts_with("$I"))
        .filter(|e| {
            std::fs::read(e.path()).ok().and_then(|b| original_de_papelera(&b)).is_some_and(|p| p.to_string_lossy().to_lowercase() == buscado)
        })
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
    let Some(apunte) = reciente else { return false };
    let contenido = apunte.path().with_file_name(apunte.file_name().to_string_lossy().replacen("$I", "$R", 1));
    let hecho = !original.exists() && std::fs::rename(contenido, original).is_ok();
    if hecho {
        let _ = std::fs::remove_file(apunte.path());
    }
    hecho
}

/// Lo que hay en el portapapeles, como archivo que abrir: el que se copió o, si es una imagen
/// suelta (una captura), un BMP temporal. Escribirlo así no cuesta comprimir nada.
pub fn pegar(h: HWND) -> Option<PathBuf> {
    const CF_DIB: u32 = 8;
    const CF_HDROP: u32 = 15;
    // SAFETY: el portapapeles se cierra siempre; el bloque se copia mientras está fijado.
    let dib = unsafe {
        OpenClipboard(Some(h)).ok()?;
        let archivo = GetClipboardData(CF_HDROP).ok().and_then(|d| {
            let mut nombre = vec![0u16; 32768];
            let n = DragQueryFileW(HDROP(d.0), 0, Some(&mut nombre)) as usize;
            (n > 0).then(|| PathBuf::from(String::from_utf16_lossy(&nombre[..n])))
        });
        let dib = archivo.is_none().then(|| {
            let bloque = HGLOBAL(GetClipboardData(CF_DIB).ok()?.0);
            let p = GlobalLock(bloque).cast::<u8>();
            if p.is_null() {
                return None;
            }
            let copia = std::slice::from_raw_parts(p, GlobalSize(bloque)).to_vec();
            let _ = GlobalUnlock(bloque);
            Some(copia)
        });
        let _ = CloseClipboard();
        if archivo.is_some() {
            return archivo;
        }
        dib.flatten()?
    };
    let bmp = bmp_de_dib(&dib)?;
    let carpeta = std::env::temp_dir().join("rustyviewer-pegado");
    std::fs::create_dir_all(&carpeta).ok()?;
    // Solo queda la última pegada.
    for viejo in std::fs::read_dir(&carpeta).ok()?.flatten() {
        let _ = std::fs::remove_file(viejo.path());
    }
    let momento = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let ruta = carpeta.join(format!("pegado-{momento}.bmp"));
    std::fs::write(&ruta, bmp).ok()?;
    Some(ruta)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_dib_gana_su_cabecera() {
        let mut dib = [40u32, 2, 1, 1 | 32 << 16, 0, 8, 0, 0, 0, 0].map(u32::to_le_bytes).concat();
        dib.extend([0; 8]);
        let bmp = bmp_de_dib(&dib).unwrap();
        assert_eq!((&bmp[..2], u32_en(&bmp, 10), bmp.len()), (&b"BM"[..], Some(54), 62));
        assert!(bmp_de_dib(&dib[..20]).is_none());
    }

    #[test]
    fn la_papelera_dice_de_donde_venia() {
        let mut i = 2u64.to_le_bytes().to_vec();
        i.extend([0; 16]);
        i.extend(8u32.to_le_bytes());
        i.extend("C:\\a.jpg".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(original_de_papelera(&i), Some(PathBuf::from("C:\\a.jpg")));
        assert_eq!(original_de_papelera(&i[..30]), None);
    }

    #[test]
    fn srt_y_vtt_dan_tiempos_y_texto_sin_etiquetas() {
        let srt = b"1\r\n00:00:01,500 --> 00:00:03,000\r\n<i>Hola</i>\r\nadi\xF3s\r\n\r\n2\r\nmal --> 1\r\nx\r\n";
        assert_eq!(subtitulos(srt), vec![(1.5, 3.0, "Hola\nadi\u{f3}s".to_string())]);
        assert_eq!(subtitulos(b"WEBVTT\n\n01:02.000 --> 01:04.000 align:start\nHi")[0].0, 62.0);
    }

    #[test]
    fn el_svg_dice_su_tamano() {
        assert_eq!(medidas_svg("<?xml?><svg width=\"24px\" height='12'>"), Some((24.0, 12.0)));
        assert_eq!(medidas_svg("<svg stroke-width=\"2\" width=\"100%\" viewBox=\"0 0 48 32\">"), Some((48.0, 32.0)));
        assert_eq!(medidas_svg("<svg>"), None);
    }

    #[test]
    fn un_psd_comprimido_se_lee_y_uno_cortado_no() {
        let mut d = b"8BPS\x00\x01\0\0\0\0\0\0\x00\x03\0\0\0\x01\0\0\0\x02\x00\x08\x00\x03".to_vec();
        d.extend([0; 12]);
        d.extend([0, 1, 0, 2, 0, 2, 0, 2]);
        d.extend([0xFF, 10, 0xFF, 20, 0xFF, 30]);
        assert_eq!(psd(&d), Some((2, 1, vec![30, 20, 10, 255, 30, 20, 10, 255])));
        assert_eq!(psd(&d[..d.len() - 1]), None);
    }

    #[test]
    fn lrc_da_tiempos_ordenados_y_corta_en_blanco() {
        let lrc = b"[ar:Alguien]\n[00:10.00][00:30,50] Estribillo\n[00:15.00]\n[00:20.00] Verso\n";
        assert_eq!(
            letras_lrc(lrc),
            vec![
                (10.0, 15.0, "Estribillo".into()),
                (20.0, 30.5, "Verso".into()),
                (30.5, 36.5, "Estribillo".into()),
            ]
        );
    }

    #[test]
    fn id3_lee_texto_y_caratula_y_aguanta_cortes() {
        let marco = |id: &[u8; 4], cuerpo: &[u8]| {
            let mut v = id.to_vec();
            v.extend((cuerpo.len() as u32).to_be_bytes());
            v.extend([0, 0]);
            v.extend_from_slice(cuerpo);
            v
        };
        let mut cuerpos = Vec::new();
        // UTF-8 (3), UTF-16 con BOM (1) y Latin-1 (0).
        cuerpos.extend(marco(b"TIT2", b"\x03Canci\xC3\xB3n\0"));
        let mut utf16 = vec![1, 0xFF, 0xFE];
        utf16.extend("Intérprete".encode_utf16().flat_map(u16::to_le_bytes));
        cuerpos.extend(marco(b"TPE1", &utf16));
        cuerpos.extend(marco(b"TALB", b"\x00Disco\0"));
        // Dos imágenes: gana la portada (tipo 3) frente a otra anterior (tipo 0).
        cuerpos.extend(marco(b"APIC", b"\x00image/png\0\x00otra\0AAA"));
        cuerpos.extend(marco(b"APIC", b"\x03image/jpeg\0\x03portada\0\xFF\xD8\xFF\xD9"));
        let n = cuerpos.len();
        let sinc = [((n >> 21) & 127) as u8, ((n >> 14) & 127) as u8, ((n >> 7) & 127) as u8, (n & 127) as u8];
        let mut tag = b"ID3\x03\x00\x00".to_vec();
        tag.extend(sinc);
        tag.extend(cuerpos);
        let leido = id3v2(&tag).unwrap();
        assert_eq!((leido.titulo.as_str(), leido.artista.as_str(), leido.album.as_str()), ("Canción", "Intérprete", "Disco"));
        assert_eq!(leido.caratula.as_deref(), Some(&b"\xFF\xD8\xFF\xD9"[..]));
        // Cortado por cualquier byte, nunca revienta.
        for k in 0..tag.len() {
            let _ = id3v2(&tag[..k]);
        }
        // Si no hay ID3v2, cae a los 128 bytes de ID3v1 al final del MP3.
        let ruta = std::env::temp_dir().join(format!("rustyviewer-id3v1-{}.mp3", std::process::id()));
        let mut mp3 = vec![0xFF, 0xFB, 0x90, 0x64];
        mp3.resize(417, 0);
        let mut v1 = [0u8; 128];
        v1[..3].copy_from_slice(b"TAG");
        v1[3..8].copy_from_slice(b"Pista");
        v1[33..38].copy_from_slice(b"Autor");
        v1[63..68].copy_from_slice(b"Obra ");
        mp3.extend(v1);
        std::fs::write(&ruta, &mp3).unwrap();
        let d = datos_audio(&ruta);
        assert_eq!((d.titulo.as_str(), d.artista.as_str(), d.album.as_str(), d.caratula), ("Pista", "Autor", "Obra", None));
        let _ = std::fs::remove_file(ruta);
    }

    #[test]
    fn flac_opus_m4a_y_wav_leen_etiquetas_y_caratula() {
        let dir = std::env::temp_dir().join(format!("rustyviewer-audio-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let bloque_pic = |img: &[u8]| {
            let mut p = Vec::new();
            p.extend(3u32.to_be_bytes());
            p.extend(9u32.to_be_bytes());
            p.extend_from_slice(b"image/png");
            p.extend(0u32.to_be_bytes());
            p.extend([0u8; 16]);
            p.extend((img.len() as u32).to_be_bytes());
            p.extend_from_slice(img);
            p
        };
        let vorbis = |campos: &[&str]| {
            let mut v = 0u32.to_le_bytes().to_vec();
            v.extend((campos.len() as u32).to_le_bytes());
            for c in campos {
                v.extend((c.len() as u32).to_le_bytes());
                v.extend_from_slice(c.as_bytes());
            }
            v
        };
        let pic = bloque_pic(b"PNGDATA");
        for k in 0..pic.len() {
            let _ = imagen_flac(&pic[..k]);
        }

        // 1) FLAC: STREAMINFO saltado + VORBIS_COMMENT + PICTURE final.
        let vc = vorbis(&["TITLE=Tema FLAC", "artist=Banda", "Album=Directo"]);
        let mut flac = b"fLaC".to_vec();
        flac.extend([0, 0, 0, 4, 1, 2, 3, 4]);
        flac.extend([4, (vc.len() >> 16) as u8, (vc.len() >> 8) as u8, vc.len() as u8]);
        flac.extend_from_slice(&vc);
        flac.extend([0x86, (pic.len() >> 16) as u8, (pic.len() >> 8) as u8, pic.len() as u8]);
        flac.extend_from_slice(&pic);
        let r_flac = dir.join("a.flac");
        std::fs::write(&r_flac, &flac).unwrap();
        let d = datos_audio(&r_flac);
        assert_eq!((d.titulo.as_str(), d.artista.as_str(), d.album.as_str(), d.caratula.as_deref()), ("Tema FLAC", "Banda", "Directo", Some(&b"PNGDATA"[..])));

        // 2) Opus en contenedor Ogg con METADATA_BLOCK_PICTURE en Base64.
        const TABLA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut b64 = String::new();
        for c in pic.chunks(3) {
            let n = ((c[0] as u32) << 16) | ((*c.get(1).unwrap_or(&0) as u32) << 8) | (*c.get(2).unwrap_or(&0) as u32);
            b64.push(TABLA[((n >> 18) & 63) as usize] as char);
            b64.push(TABLA[((n >> 12) & 63) as usize] as char);
            if c.len() > 1 { b64.push(TABLA[((n >> 6) & 63) as usize] as char); } else { b64.push('='); }
            if c.len() > 2 { b64.push(TABLA[(n & 63) as usize] as char); } else { b64.push('='); }
        }
        let pagina_ogg = |paq: &[u8]| {
            let mut p = b"OggS".to_vec();
            p.extend([0u8; 22]);
            p.push(1);
            p.push(paq.len() as u8);
            p.extend_from_slice(paq);
            p
        };
        let mut opus_tags = b"OpusTags".to_vec();
        opus_tags.extend(vorbis(&["TITLE=Voz", "ARTIST=Locutor", &format!("METADATA_BLOCK_PICTURE={b64}")]));
        let mut ogg = pagina_ogg(b"OpusHead\x01\x02");
        ogg.extend(pagina_ogg(&opus_tags));
        let r_opus = dir.join("b.opus");
        std::fs::write(&r_opus, &ogg).unwrap();
        let d = datos_audio(&r_opus);
        assert_eq!((d.titulo.as_str(), d.artista.as_str(), d.caratula.as_deref()), ("Voz", "Locutor", Some(&b"PNGDATA"[..])));

        // 3) M4A: ftyp + mdat saltado + moov > udta > meta > ilst.
        let caja = |id: &[u8; 4], cuerpo: &[u8]| {
            let mut v = ((8 + cuerpo.len()) as u32).to_be_bytes().to_vec();
            v.extend_from_slice(id);
            v.extend_from_slice(cuerpo);
            v
        };
        let item = |id: &[u8; 4], tipo: u32, val: &[u8]| {
            let mut d = tipo.to_be_bytes().to_vec();
            d.extend([0u8; 4]);
            d.extend_from_slice(val);
            caja(id, &caja(b"data", &d))
        };
        let mut ilst = Vec::new();
        ilst.extend(item(b"\xA9nam", 1, b"Pista M4A"));
        ilst.extend(item(b"\xA9ART", 1, b"Solista"));
        ilst.extend(item(b"\xA9alb", 1, b"LP"));
        ilst.extend(item(b"covr", 13, b"JPGDATA"));
        for k in 0..ilst.len() {
            let _ = ilst_m4a(&ilst[..k], &mut DatosAudio::default());
        }
        let mut meta_c = vec![0u8; 4];
        meta_c.extend(caja(b"ilst", &ilst));
        let mut m4a = caja(b"ftyp", b"M4A \0\0\0\0");
        m4a.extend(caja(b"mdat", &[0u8; 64]));
        m4a.extend(caja(b"moov", &caja(b"udta", &caja(b"meta", &meta_c))));
        let r_m4a = dir.join("c.m4a");
        std::fs::write(&r_m4a, &m4a).unwrap();
        let d = datos_audio(&r_m4a);
        assert_eq!((d.titulo.as_str(), d.artista.as_str(), d.album.as_str(), d.caratula.as_deref()), ("Pista M4A", "Solista", "LP", Some(&b"JPGDATA"[..])));

        // 4) WAV: RIFF/WAVE con data saltado y LIST INFO.
        let mut info = b"INFO".to_vec();
        for (id, s) in [(b"INAM", "Muestra\0"), (b"IART", "Estudio\0"), (b"IPRD", "Sesion\0")] {
            info.extend_from_slice(id);
            info.extend((s.len() as u32).to_le_bytes());
            info.extend_from_slice(s.as_bytes());
            if s.len() % 2 == 1 { info.push(0); }
        }
        let mut wav = b"RIFF\0\0\0\0WAVEdata\x04\0\0\0\0\0\0\0LIST".to_vec();
        wav.extend((info.len() as u32).to_le_bytes());
        wav.extend_from_slice(&info);
        let r_wav = dir.join("d.wav");
        std::fs::write(&r_wav, &wav).unwrap();
        let d = datos_audio(&r_wav);
        assert_eq!((d.titulo.as_str(), d.artista.as_str(), d.album.as_str()), ("Muestra", "Estudio", "Sesion"));

        let _ = std::fs::remove_dir_all(dir);
    }
}
