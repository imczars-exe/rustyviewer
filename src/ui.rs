//! La interfaz: barra superior con ruta, lista lateral, barra de video y de estado.

use crate::files::{self, extension, es_video, nombre, reloj};
use crate::gfx::{Alinear, Gfx, ICONOS, rect};
use crate::{App, Contenido};
use std::path::PathBuf;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

const LISTA: char = '\u{E700}';
const CARPETA: char = '\u{E8B7}';
const ANTERIOR: char = '\u{E76B}';
const SIGUIENTE: char = '\u{E76C}';
const ATRAS: char = '\u{E72B}';
const ADELANTE: char = '\u{E72A}';
const PLAY: char = '\u{E768}';
const PAUSA: char = '\u{E769}';
const VOLUMEN: char = '\u{E767}';
const MUDO: char = '\u{E74F}';
const COMPLETA: char = '\u{E740}';
const VENTANA: char = '\u{E73F}';
const GIRAR: char = '\u{E7AD}';
const ACERCAR: char = '\u{E8A3}';
const ALEJAR: char = '\u{E71F}';
const AJUSTAR: char = '\u{E9A6}';
const FOTO: char = '\u{EB9F}';
const VIDEO: char = '\u{E714}';
const MINIMIZAR: char = '\u{E921}';
const MAXIMIZAR: char = '\u{E922}';
const RESTAURAR: char = '\u{E923}';
const CERRAR: char = '\u{E8BB}';

#[derive(Clone)]
pub enum Zona {
    Lista,
    Anterior,
    Siguiente,
    Atras,
    Adelante,
    Minimizar,
    Maximizar,
    Cerrar,
    Alejar,
    Acercar,
    Ajustar,
    Girar,
    Completa,
    Pausa,
    Silencio,
    Volumen,
    Tiempo,
    Abrir(PathBuf),
    Carpeta(Option<PathBuf>),
    /// Fondo de un panel: se traga los clics.
    Nada,
}

/// Contexto de un fotograma: dibuja y apunta las zonas pulsables.
struct Lienzo<'a> {
    g: &'a mut Gfx,
    app: &'a mut App,
}

fn dentro(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

impl Lienzo<'_> {
    fn px(&self, v: f32) -> f32 {
        (v * self.app.escala).round()
    }

    fn zona(&mut self, r: D2D_RECT_F, z: Zona) -> bool {
        let (x, y) = self.app.raton;
        self.app.zonas.push((r, z));
        dentro(&r, x, y)
    }

    fn texto(&mut self, s: &str, medida: f32, r: D2D_RECT_F, c: files::Rgb, al: Alinear) {
        let medida = medida * self.app.escala * self.app.aspecto.escala_texto;
        self.g.texto(s, &self.app.aspecto.letra, medida, r, c, al);
    }

    fn icono(&mut self, cx: f32, cy: f32, ch: char, medida: f32, c: files::Rgb) {
        let h = self.px(16.0);
        let medida = medida * self.app.escala;
        self.g.texto(&ch.to_string(), ICONOS, medida, rect(cx - h, cy - h, cx + h, cy + h), c, Alinear::Centro);
    }

    fn boton(&mut self, cx: f32, cy: f32, ch: char, z: Zona, c: files::Rgb) {
        let h = self.px(16.0);
        let r = rect(cx - h, cy - h, cx + h, cy + h);
        if self.zona(r, z) {
            self.g.caja(r, self.px(6.0), self.app.aspecto.elegido);
        }
        self.icono(cx, cy, ch, 15.0, c);
    }

    fn panel(&mut self, r: D2D_RECT_F, radio: f32) {
        self.g.caja(r, radio, self.app.aspecto.barra);
        self.g.contorno(r, radio, self.app.aspecto.borde, 1.0);
    }

    fn herramientas(&self) -> [(char, Zona); 5] {
        [
            (ALEJAR, Zona::Alejar),
            (ACERCAR, Zona::Acercar),
            (AJUSTAR, Zona::Ajustar),
            (GIRAR, Zona::Girar),
            (if self.app.completa { VENTANA } else { COMPLETA }, Zona::Completa),
        ]
    }

    fn superior(&mut self, ancho: f32, alto: f32) {
        let y = alto / 2.0;
        let (texto, acento) = (self.app.aspecto.texto, self.app.aspecto.acento);
        self.boton(self.px(24.0), y, LISTA, Zona::Lista, if self.app.paneles { acento } else { texto });
        let tenue = self.app.aspecto.borde;
        let (atras, adelante) = (self.app.historial.puede(-1), self.app.historial.puede(1));
        self.boton(self.px(64.0), y, ATRAS, Zona::Atras, if atras { texto } else { tenue });
        self.boton(self.px(100.0), y, ADELANTE, Zona::Adelante, if adelante { texto } else { tenue });
        let ventana = [
            (MINIMIZAR, Zona::Minimizar),
            (if self.app.maximizada { RESTAURAR } else { MAXIMIZAR }, Zona::Maximizar),
            (CERRAR, Zona::Cerrar),
        ];
        for (i, (ch, z)) in ventana.into_iter().enumerate() {
            let x0 = ancho - self.px(46.0) * (3 - i) as f32;
            let r = rect(x0, 0.0, x0 + self.px(46.0), alto - 1.0);
            let cerrar = matches!(z, Zona::Cerrar);
            let encima = self.zona(r, z);
            if encima {
                self.g.caja(r, 0.0, if cerrar { [0.77, 0.17, 0.11] } else { self.app.aspecto.elegido });
            }
            self.icono(x0 + self.px(23.0), y, ch, 10.0, if cerrar && encima { [1.0; 3] } else { texto });
        }
        let mut derecha = ancho - self.px(46.0) * 3.0 - self.px(28.0);
        let raya = derecha + self.px(22.0);
        self.g.caja(rect(raya, self.px(14.0), raya + 1.0, alto - self.px(14.0)), 0.0, self.app.aspecto.borde);
        for (ch, z) in self.herramientas().into_iter().rev() {
            self.boton(derecha, y, ch, z, texto);
            derecha -= self.px(36.0);
        }
        let (x0, x1) = (self.px(128.0), derecha - self.px(4.0));
        if x1 - x0 >= self.px(120.0) {
            self.panel(rect(x0, y - self.px(17.0), x1, y + self.px(17.0)), self.px(17.0));
            self.ruta(x0, x1, y);
        }
    }

    /// Ruta como la del Explorador: cada carpeta se puede pulsar.
    fn ruta(&mut self, x0: f32, x1: f32, y: f32) {
        let (tenue, texto) = (self.app.aspecto.tenue, self.app.aspecto.texto);
        let Some(dir) = self.app.carpeta_visible() else {
            let h = self.px(14.0);
            self.texto("rustyviewer", 14.0, rect(x0 + self.px(16.0), y - h, x1, y + h), tenue, Alinear::Izquierda);
            return;
        };
        let mut migas: Vec<(String, Zona)> =
            dir.ancestors().map(|p| (nombre(p), Zona::Carpeta(Some(p.to_path_buf())))).collect();
        migas.reverse();
        let carpetas = migas.len();
        if self.app.explorando.is_none()
            && let Some(a) = &self.app.archivo
        {
            migas.push((nombre(a), Zona::Carpeta(None)));
        }
        let (margen, sep) = (self.px(7.0), self.px(16.0));
        let medida = 14.0 * self.app.escala * self.app.aspecto.escala_texto;
        let anchos: Vec<f32> =
            migas.iter().map(|m| self.g.ancho_texto(&m.0, &self.app.aspecto.letra, medida) + margen * 2.0).collect();
        let (izq, der) = (x0 + self.px(36.0), x1 - self.px(10.0));
        // Si no cabe, se ocultan las carpetas más lejanas tras "…", que sube hasta ellas.
        let mut primera = migas.len() - 1;
        let mut total = anchos[primera];
        while primera > 0 && total + sep + anchos[primera - 1] <= der - izq - self.px(40.0) {
            primera -= 1;
            total += sep + anchos[primera];
        }
        let mut visibles: Vec<(String, Zona, f32)> = Vec::new();
        if primera > 0 {
            let destino = migas[primera.min(carpetas) - 1].1.clone();
            visibles.push(("…".into(), destino, margen * 2.0 + self.px(14.0)));
        }
        visibles.extend(migas.into_iter().zip(anchos).skip(primera).map(|((s, z), a)| (s, z, a)));
        self.icono(x0 + self.px(20.0), y, CARPETA, 14.0, self.app.aspecto.acento);
        let (mut x, n) = (izq, visibles.len());
        for (i, (s, z, a)) in visibles.into_iter().enumerate() {
            let fin = der.min(x + a);
            if fin - x < margen * 2.0 {
                break;
            }
            let r = rect(x, y - self.px(13.0), fin, y + self.px(13.0));
            if self.zona(r, z) {
                self.g.caja(r, self.px(6.0), self.app.aspecto.elegido);
            }
            let color = if i + 1 == n { texto } else { tenue };
            self.texto(&s, 14.0, rect(x + margen, r.top, fin - self.px(3.0), r.bottom), color, Alinear::Izquierda);
            x = fin;
            if i + 1 < n {
                self.texto("›", 14.0, rect(x, r.top, x + sep, r.bottom), tenue, Alinear::Centro);
                x += sep;
            }
        }
    }

    fn lateral(&mut self, x1: f32, y0: f32, y1: f32) {
        let a = self.app.aspecto.clone();
        self.panel(rect(self.px(8.0), y0, x1, y1), self.px(14.0));
        let h = self.px(12.0);
        self.texto(self.app.textos().archivos, 13.0, rect(self.px(20.0), y0 + self.px(18.0) - h, x1, y0 + self.px(18.0) + h), a.tenue, Alinear::Izquierda);
        let (arriba, fila) = (y0 + self.px(34.0), self.px(40.0));
        let dir = self.app.carpeta_visible();
        let ncarpetas = self.app.carpetas.len();
        let total = ncarpetas + self.app.archivos.len();
        let visibles = (((y1 - arriba) / fila).floor() as usize).max(1);
        // Al cambiar de archivo, la lista lo sigue.
        if self.app.seguir
            && let Some(i) = self.app.posicion().map(|i| i + ncarpetas)
        {
            if i < self.app.desplazamiento || i >= self.app.desplazamiento + visibles {
                self.app.desplazamiento = i;
            }
            self.app.seguir = false;
        }
        self.app.desplazamiento = self.app.desplazamiento.min(total.saturating_sub(visibles));
        self.app.area_lista = Some(rect(0.0, y0, x1, y1));
        for n in self.app.desplazamiento..total.min(self.app.desplazamiento + visibles) {
            let es_carpeta = n < ncarpetas;
            let ruta = if es_carpeta { self.app.carpetas[n].clone() } else { self.app.archivos[n - ncarpetas].clone() };
            let y = arriba + (n - self.app.desplazamiento) as f32 * fila;
            let actual = self.app.archivo.as_ref() == Some(&ruta);
            let r = rect(self.px(14.0), y, x1 - self.px(6.0), y + fila - self.px(2.0));
            let z = if es_carpeta { Zona::Carpeta(Some(ruta.clone())) } else { Zona::Abrir(ruta.clone()) };
            let encima = self.zona(r, z);
            if actual || encima {
                self.g.caja(r, self.px(10.0), if actual { a.elegido } else { a.hover });
            }
            if actual {
                self.g.caja(rect(r.left, y + self.px(8.0), r.left + self.px(3.0), y + fila - self.px(10.0)), self.px(2.0), a.acento);
            }
            let (tw, th) = (self.px(40.0), self.px(30.0));
            let (tx, ty) = (self.px(24.0), y + ((fila - self.px(2.0) - th) / 2.0).floor());
            let marco = rect(tx, ty, tx + tw, ty + th);
            if es_carpeta {
                self.icono(tx + tw / 2.0, ty + th / 2.0, CARPETA, 18.0, a.tenue);
            } else if let Some((bmp, w, h)) = self.app.miniatura(&ruta) {
                // Recorte centrado con la proporción del marco.
                let (w, h) = (w as f32, h as f32);
                let e = (tw / w).max(th / h);
                let (cw, ch) = (tw / e, th / e);
                let origen = rect((w - cw) / 2.0, (h - ch) / 2.0, (w + cw) / 2.0, (h + ch) / 2.0);
                self.g.recortar(marco);
                self.g.imagen(&bmp, marco, 0.0, Some(origen));
                self.g.soltar_recorte();
                let fondo = if actual { a.elegido } else if encima { a.hover } else { a.barra };
                self.g.esquinas(marco, self.px(5.0), fondo);
            } else {
                self.icono(tx + tw / 2.0, ty + th / 2.0, if es_video(&ruta) { VIDEO } else { FOTO }, 16.0, a.acento);
            }
            self.texto(&nombre(&ruta), 14.0, rect(tx + tw + self.px(10.0), y, r.right - self.px(6.0), y + fila - self.px(2.0)), a.texto, Alinear::Izquierda);
        }
        if total == 0 && dir.is_some() {
            self.texto(self.app.textos().vacia, 13.0, rect(self.px(24.0), arriba, x1, arriba + fila), a.tenue, Alinear::Izquierda);
        }
    }

    fn estado(&mut self, ancho: f32, y0: f32, y1: f32) {
        let tenue = self.app.aspecto.tenue;
        let n = self.app.posicion().map_or(0, |i| i + 1);
        let total = if self.app.explorando.is_none() { self.app.archivos.len() } else { 0 };
        let r = rect(self.px(16.0), y0, ancho - self.px(16.0), y1);
        if total > 0 {
            self.texto(&format!("{n} {} {total}", self.app.textos().de), 12.0, r, tenue, Alinear::Izquierda);
        }
        let Some(a) = &self.app.archivo else { return };
        let mut partes = vec![extension(a).to_uppercase()];
        let (w, h) = self.app.medidas();
        if w > 0 {
            partes.push(format!("{w} × {h}"));
        }
        if let Some(b) = self.app.bytes {
            partes.push(if b >= 1 << 20 { format!("{:.1} MB", b as f64 / 1048576.0) } else { format!("{} KB", b.div_ceil(1024)) });
        }
        self.texto(&partes.join("    "), 12.0, r, tenue, Alinear::Derecha);
    }

    fn deslizador(&mut self, x0: f32, x1: f32, y: f32, f: f32) {
        let (borde, acento) = (self.app.aspecto.borde, self.app.aspecto.acento);
        let h = self.px(2.0);
        self.g.caja(rect(x0, y - h, x1, y + h), h, borde);
        if f > 0.0 {
            self.g.caja(rect(x0, y - h, x0 + (x1 - x0) * f, y + h), h, acento);
        }
    }

    /// Barra de reproducción centrada en la altura `y`.
    fn reproduccion(&mut self, x0: f32, x1: f32, y: f32) {
        let Contenido::Video(v) = &self.app.contenido else { return };
        // SAFETY: consultas al motor de video.
        let (t, d, pausado) = unsafe { (v.motor.GetCurrentTime(), v.motor.GetDuration(), !v.reproduciendo()) };
        let a = self.app.aspecto.clone();
        self.boton(x0 + self.px(24.0), y, if pausado { PLAY } else { PAUSA }, Zona::Pausa, a.acento);
        let (va, vb) = (x1 - self.px(104.0), x1 - self.px(20.0));
        let mudo = self.app.silencio;
        self.boton(va - self.px(24.0), y, if mudo { MUDO } else { VOLUMEN }, Zona::Silencio, a.texto);
        let nivel = if mudo { 0.0 } else { self.app.volumen as f32 };
        self.deslizador(va, vb, y, nivel);
        let (perilla, k) = (va + (vb - va) * nivel, self.px(5.0));
        self.g.caja(rect(perilla - k, y - k, perilla + k, y + k), k, a.texto);
        self.zona(rect(va - self.px(6.0), y - self.px(12.0), vb + self.px(6.0), y + self.px(12.0)), Zona::Volumen);
        self.app.pista_volumen = (va, vb);
        self.app.area_volumen = Some(rect(va - self.px(40.0), y - self.px(16.0), x1, y + self.px(16.0)));
        let h = self.px(12.0);
        self.texto(&reloj(t), 12.0, rect(x0 + self.px(48.0), y - h, x0 + self.px(100.0), y + h), a.tenue, Alinear::Izquierda);
        self.texto(&reloj(d), 12.0, rect(x1 - self.px(204.0), y - h, x1 - self.px(152.0), y + h), a.tenue, Alinear::Derecha);
        let (ta, tb) = (x0 + self.px(100.0), x1 - self.px(212.0));
        if tb > ta {
            let f = if d.is_finite() && d > 0.0 { (t / d).clamp(0.0, 1.0) as f32 } else { 0.0 };
            self.deslizador(ta, tb, y, f);
            self.zona(rect(ta, y - h, tb, y + h), Zona::Tiempo);
            self.app.pista_tiempo = (ta, tb);
        }
    }

    /// En pantalla completa: una sola barra flotante.
    fn flotante(&mut self, ancho: f32, alto: f32) {
        let mut botones = vec![(ANTERIOR, Zona::Anterior), (SIGUIENTE, Zona::Siguiente)];
        botones.extend(self.herramientas());
        let (paso, medio, y) = (self.px(40.0), ancho / 2.0, alto - self.px(36.0));
        let mitad = botones.len() as f32 * paso / 2.0 + self.px(6.0);
        let caja = rect(medio - mitad, y - self.px(24.0), medio + mitad, y + self.px(24.0));
        self.panel(caja, self.px(10.0));
        self.zona(caja, Zona::Nada);
        let texto = self.app.aspecto.texto;
        for (i, (ch, z)) in botones.into_iter().enumerate() {
            self.boton(medio - mitad + self.px(6.0) + (i as f32 + 0.5) * paso, y, ch, z, texto);
        }
        if matches!(self.app.contenido, Contenido::Video(_)) {
            let w = self.px(640.0).min(ancho - self.px(32.0));
            let vy = y - self.px(56.0);
            let caja = rect(medio - w / 2.0, vy - self.px(22.0), medio + w / 2.0, vy + self.px(22.0));
            self.panel(caja, self.px(10.0));
            self.zona(caja, Zona::Nada);
            self.reproduccion(caja.left, caja.right, vy);
        }
    }

    /// La foto o el cuadro de video, ajustado a `area` con zoom, giro y desplazamiento.
    fn archivo(&mut self, area: D2D_RECT_F) {
        self.app.area_media = area;
        let (bmp, giro_propio) = match &mut self.app.contenido {
            Contenido::Foto(f) => (f.cuadros.get(self.app.cuadro).map(|c| c.0.clone()), f.giro),
            Contenido::Video(v) => (v.cuadro(self.g), 0.0),
            _ => (None, 0.0),
        };
        let Some(bmp) = bmp else { return };
        let (w, h) = self.app.medidas();
        let giro = (giro_propio + self.app.giro) % 360.0;
        let tumbada = (giro / 90.0).round() as i32 % 2 != 0;
        let (vw, vh) = if tumbada { (h, w) } else { (w, h) };
        let (aw, ah) = (area.right - area.left, area.bottom - area.top);
        let e = (aw / vw as f32).min(ah / vh as f32) * 2f32.powf(self.app.zoom);
        let (dw, dh) = (w as f32 * e, h as f32 * e);
        let (cx, cy) = ((area.left + area.right) / 2.0 + self.app.despl.0, (area.top + area.bottom) / 2.0 + self.app.despl.1);
        self.g.recortar(area);
        self.g.imagen(&bmp, rect(cx - dw / 2.0, cy - dh / 2.0, cx + dw / 2.0, cy + dh / 2.0), giro, None);
        if !self.app.completa {
            // Esquinas redondas en la parte visible.
            let (mw, mh) = if tumbada { (dh, dw) } else { (dw, dh) };
            let visible = rect((cx - mw / 2.0).max(area.left), (cy - mh / 2.0).max(area.top), (cx + mw / 2.0).min(area.right), (cy + mh / 2.0).min(area.bottom));
            let radio = self.px(16.0).min((visible.right - visible.left) / 2.0).min((visible.bottom - visible.top) / 2.0);
            if radio > 0.0 {
                self.g.esquinas(visible, radio, self.app.aspecto.fondo);
            }
        }
        self.g.soltar_recorte();
    }
}

pub fn dibujar(g: &mut Gfx, app: &mut App, ancho: f32, alto: f32) {
    app.zonas.clear();
    app.area_lista = None;
    app.area_volumen = None;
    let fondo = app.aspecto.fondo;
    g.empezar(fondo);
    let mut l = Lienzo { g, app };
    let tenue = l.app.aspecto.tenue;
    let centro = |l: &mut Lienzo, s: &str, r: D2D_RECT_F| l.texto(s, 18.0, r, tenue, Alinear::Centro);
    let vacio = matches!(l.app.contenido, Contenido::Nada) && l.app.explorando.is_none();
    let mensaje = match &l.app.contenido {
        Contenido::Error(nombre) => Some(format!("{} {nombre}", l.app.textos().no_abre)),
        Contenido::Nada => Some(l.app.textos().arrastra.to_string()),
        _ => None,
    };
    if l.app.completa {
        let area = rect(0.0, 0.0, ancho, alto);
        l.archivo(area);
        if let Some(m) = &mensaje {
            centro(&mut l, m, area);
        }
        if l.app.controles_visibles() {
            l.flotante(ancho, alto);
        }
    } else {
        let (cabeza, pie) = (l.px(52.0), l.px(28.0));
        l.app.cabeza = cabeza;
        let video = matches!(l.app.contenido, Contenido::Video(_));
        let lado = if l.app.paneles && !vacio && ancho >= l.px(600.0) { l.px(264.0) } else { 0.0 };
        let barra = if video { l.px(44.0) } else { 0.0 };
        let m = l.px(8.0);
        let area = rect(lado + m, cabeza + m, ancho - m, alto - pie - barra - m);
        l.archivo(area);
        if let Some(t) = &mensaje {
            centro(&mut l, t, area);
        }
        l.superior(ancho, cabeza);
        if lado > 0.0 {
            l.lateral(lado, cabeza, alto - pie);
        }
        if video {
            let caja = rect(lado + m, alto - pie - barra, ancho - m, alto - pie);
            l.panel(caja, l.px(14.0));
            l.reproduccion(caja.left, caja.right, alto - pie - barra / 2.0);
        }
        if !vacio {
            l.estado(ancho, alto - pie, alto);
        }
    }
    l.g.terminar();
}
