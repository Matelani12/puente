//! Lo que comparten las pantallas del puente: botones, listas que se deslizan con el dedo y textos.
use super::puro;
use crate::jei::textos::con_nombres;
use mod_api::{ClientHost, DrawContext, Identifier, ItemStack, SoundPlay};
use serde_json::Value;

/// Menos que esto es un toque; más, deslizar.
const TOQUE: f32 = 4.0;
pub const GRIS: u32 = 0xFFA0_A0B8;
pub const BLANCO: u32 = 0xFFFF_FFFF;
pub const VERDE: u32 = 0xFF2E_7D32;
pub const ROJO: u32 = 0xFF70_3030;
pub const PIEDRA: u32 = 0xFF50_5058;

/// `T`: lo que se puede pedir tocando.
pub struct Tactil<T> {
    /// Lo que se puede tocar y lo que se puede deslizar, según lo último que se dibujó.
    pub toques: Vec<([f32; 4], T)>,
    listas: Vec<([f32; 4], f32)>,
    /// Cuánto bajó cada lista.
    pub bajas: [f32; 2],
    /// Dónde empezó, cuánto se movió y qué había debajo entonces: la lista puede cambiar mientras.
    dedo: Option<([f32; 2], f32, Option<T>)>,
}

impl<T> Default for Tactil<T> {
    fn default() -> Self {
        Self { toques: Vec::new(), listas: Vec::new(), bajas: [0.0; 2], dedo: None }
    }
}

impl<T: Clone> Tactil<T> {
    /// Antes de volver a dibujar.
    pub fn limpiar(&mut self) {
        self.toques.clear();
        self.listas.clear();
    }

    pub fn boton(&mut self, draw: &mut dyn DrawContext, r: [f32; 4], texto: &str, fondo: u32, mouse: [f32; 2], que: T) {
        boton(draw, r, texto, fondo, mouse);
        self.toques.push((r, que));
    }

    /// Un sitio que se puede tocar aunque no parezca un botón.
    pub fn toque(&mut self, r: [f32; 4], que: T) {
        self.toques.push((r, que));
    }

    /// Apunta la lista número `i` y dice cuánto está bajada.
    pub fn lista(&mut self, i: usize, zona: [f32; 4], filas: usize, alto: f32) -> f32 {
        let tope = (filas as f32 * alto - zona[3]).max(0.0);
        self.listas.push((zona, tope));
        self.bajas[i] = self.bajas[i].clamp(0.0, tope);
        self.bajas[i]
    }

    pub fn barra(&self, draw: &mut dyn DrawContext, i: usize) {
        let Some(([x, y, w, h], tope)) = self.listas.get(i).copied().filter(|(_, t)| *t > 0.0) else { return };
        let alto = (h * h / (h + tope)).max(12.0);
        draw.fill([x + w - 3.0, y + (h - alto) * self.bajas[i] / tope, 2.0, alto], 0xC0FF_FFFF);
    }

    fn mover(&mut self, donde: [f32; 2], cuanto: f32) {
        if let Some((i, (_, tope))) = self.listas.iter().enumerate().find(|(_, (z, _))| dentro(*z, donde)) {
            self.bajas[i] = (self.bajas[i] + cuanto).clamp(0.0, *tope);
        }
    }

    pub fn pulsar(&mut self, mouse: [f32; 2], button: i32) -> bool {
        let debajo = self.toques.iter().find(|(r, _)| dentro(*r, mouse)).map(|(_, t)| t.clone());
        self.dedo = (button == 0).then_some((mouse, 0.0, debajo));
        button == 0
    }

    pub fn arrastrar(&mut self, delta: [f32; 2]) -> bool {
        let Some((donde, movido, _)) = &mut self.dedo else { return false };
        *movido += delta[0].abs() + delta[1].abs();
        let donde = *donde;
        if *movido > TOQUE {
            self.mover(donde, -delta[1]);
        }
        true
    }

    /// Se levantó el dedo: si estaba puesto aquí, y lo que tocó.
    pub fn soltar(&mut self, host: &mut dyn ClientHost) -> (bool, Option<T>) {
        let Some((_, movido, debajo)) = self.dedo.take() else { return (false, None) };
        let que = debajo.filter(|_| movido <= TOQUE);
        if que.is_some() {
            host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click").with_volume(0.25), 0);
        }
        (true, que)
    }

    pub fn rueda(&mut self, mouse: [f32; 2], scroll: f64) -> bool {
        self.mover(mouse, -scroll as f32 * 22.0);
        true
    }
}

pub fn dentro(r: [f32; 4], p: [f32; 2]) -> bool {
    p[0] >= r[0] && p[0] < r[0] + r[2] && p[1] >= r[1] && p[1] < r[1] + r[3]
}

pub fn corta(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let (x, y) = (a[0].max(b[0]), a[1].max(b[1]));
    [x, y, (a[0] + a[2]).min(b[0] + b[2]) - x, (a[1] + a[3]).min(b[1] + b[3]) - y]
}

pub fn boton(draw: &mut dyn DrawContext, r: [f32; 4], texto: &str, fondo: u32, mouse: [f32; 2]) {
    let [x, y, w, h] = r;
    draw.fill(r, if dentro(r, mouse) { BLANCO } else { 0xFF00_0000 });
    draw.fill([x + 1.0, y + 1.0, w - 2.0, h - 2.0], fondo);
    let t = puro::que_quepa(texto, w - 4.0, |t| draw.text_width(t));
    draw.text(&t, [x + (w - draw.text_width(&t)) / 2.0, y + (h - 8.0) / 2.0], BLANCO, true);
}

/// Un texto en varias líneas, como mucho `tope`. `centro`: centradas en la zona.
pub fn parrafo(draw: &mut dyn DrawContext, [x, y, w, _]: [f32; 4], texto: &str, tope: usize, color: u32, centro: bool) {
    let Ok(fuente) = Identifier::parse("minecraft:default") else { return };
    let lineas = draw.wrap_text(&mod_api::Text::literal(texto.to_owned()), w).unwrap_or_default();
    for (i, l) in lineas.iter().take(tope).enumerate() {
        let dx = if centro { (w - draw.text_width_styled(l)) / 2.0 } else { 0.0 };
        let _ = draw.text_with_font(&fuente, l, [x + dx, y + i as f32 * 10.0], color, true);
    }
}

pub fn centrado(draw: &mut dyn DrawContext, zona: [f32; 4], texto: &str, y: f32, color: u32) {
    parrafo(draw, [zona[0] + 6.0, y, zona[2] - 12.0, 0.0], texto, usize::MAX, color, true);
}

/// El título y la línea de debajo, arriba de la pantalla.
pub fn cabecera(draw: &mut dyn DrawContext, titulo: &str, abajo: &str, color: u32) {
    let ancho = draw.size()[0];
    for (t, y, color) in [(titulo, 6.0, BLANCO), (abajo, 18.0, color)] {
        let t = puro::que_quepa(t, ancho - 8.0, |t| draw.text_width(t));
        draw.text(&t, [(ancho - draw.text_width(&t)) / 2.0, y], color, true);
    }
}

pub fn nombre_en_el_juego(host: &dyn ClientHost, clase: &str, id: &str) -> Option<String> {
    let clases: &[&str] = match clase {
        "fluido" => &["block", "fluid", "fluid_type"],
        "efecto" => &["effect"],
        "criatura" => &["entity"],
        _ => &["item", "block"],
    };
    let id = id.replace(':', ".").replace('/', ".");
    clases.iter().find_map(|c| host.translate(&format!("{c}.{id}")))
}

/// Los nombres marcados de un texto del servidor, en el idioma del jugador.
pub fn en_su_idioma(host: &dyn ClientHost, texto: &str) -> String {
    con_nombres(texto, &|clase, id| nombre_en_el_juego(host, clase, id))
}

/// `[id, título]` → el título en el idioma del jugador.
pub fn titulo(host: &dyn ClientHost, cosa: &Value) -> String {
    en_su_idioma(host, cosa[1].as_str().unwrap_or("?"))
}

/// El dibujo de un objeto o un líquido. Devuelve lo que ocupa.
pub fn icono(host: &dyn ClientHost, draw: &mut dyn DrawContext, id: &Value, at: [f32; 2]) -> f32 {
    let id = id.as_str().unwrap_or_default();
    if let Some(f) = id.strip_prefix("fluido:") {
        draw.fluid(f, at, 16.0);
        return 20.0;
    }
    let pila = id.strip_prefix("objeto:").and_then(|o| host.item_key(&Identifier::parse(o).ok()?)).and_then(|k| ItemStack::new(k, 1));
    match pila {
        Some(p) if draw.item_stack(&p, at, 16.0) => 20.0,
        _ => 0.0,
    }
}
