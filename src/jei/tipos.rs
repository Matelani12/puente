//! Lo que cruza hasta «JEI para Starling»: solo tipos de `std` y `mod_api`, así que
//! son los mismos en las dos bibliotecas. Es la forma que pide su `jei_plugin_v1`
//! (JEI para Starling 26.3.4, licencia MIT, `src/api/bridge.rs`); aquí solo se
//! declaran los tipos, sin código suyo. Si JEI cambia la forma, cambia el nombre
//! del registro y este complemento simplemente no se ve: no hay conversiones a ciegas.
use mod_api::{ClientHost, DrawContext, FluidStack, ItemStack, ScreenView, Text};
use std::any::Any;
use std::sync::Arc;

pub type Carga = Arc<dyn Any + Send + Sync>;
type Area = [i32; 4];
type Propio = (String, String, Text, String, Option<Carga>);
/// Objeto, fluido o ingrediente propio: uno de los tres.
pub type Ingrediente = (Option<ItemStack>, Option<FluidStack>, Option<Propio>);
/// Papel (0 entrada, 1 salida), sitio, ingredientes, nombre, ayuda, `[fondo, marco]`, índice.
pub type Hueco = (u8, Area, Vec<Ingrediente>, Option<String>, Vec<Text>, [bool; 2], usize);
pub type Receta = (Option<String>, Carga);
type Focos = Vec<(u8, Ingrediente)>;
/// Huecos, ingredientes invisibles, sin forma, sitio del botón, huecos enlazados.
pub type Dibujo = (
    Vec<Hueco>,
    Vec<(u8, Vec<Ingrediente>)>,
    Option<Option<(i32, i32)>>,
    Option<(i32, i32)>,
    Vec<Vec<usize>>,
);
pub type Icono = (Option<String>, Option<Ingrediente>);
type Rechazo = (Option<Box<Text>>, Option<Vec<usize>>);

type Subtipo = Arc<dyn Fn(&Ingrediente, bool) -> Option<String> + Send + Sync>;
type Clase = (
    String,
    Arc<dyn Fn(&Propio) -> Text + Send + Sync>,
    Arc<dyn Fn(&Propio, bool) -> String + Send + Sync>,
    Arc<dyn Fn(&Propio) -> Vec<Text> + Send + Sync>,
    Arc<dyn Fn(&mut dyn DrawContext, &Propio, [f32; 2], f32) + Send + Sync>,
);
/// Tipo, título, tamaño, icono y borde; después los métodos de la categoría.
pub type Categoria = (
    (String, Text, [i32; 2], Option<Icono>, bool),
    Arc<dyn Fn(&Receta, &Focos) -> Dibujo + Send + Sync>,
    Arc<dyn Fn(&Receta, &[Hueco], &mut dyn DrawContext, [f32; 2], [f32; 2], i32) + Send + Sync>,
    Arc<dyn Fn(&Receta, &[Hueco], [f32; 2]) -> Vec<Text> + Send + Sync>,
    Arc<dyn Fn(&mut dyn DrawContext, [f32; 2], i32) + Send + Sync>,
    Arc<dyn Fn(&Receta) -> bool + Send + Sync>,
    Arc<dyn Fn(&Receta, &[Hueco]) -> Option<(usize, Ingrediente)> + Send + Sync>,
    Arc<dyn Fn(&Receta, &Focos) -> bool + Send + Sync>,
);
type Traspaso = (
    Option<String>,
    String,
    Arc<dyn Fn(&mut dyn ClientHost, &Receta, &[Hueco]) -> Result<(), Rechazo> + Send + Sync>,
    Arc<dyn Fn(&mut dyn ClientHost, &Receta, &[Hueco], bool) -> Result<(), Rechazo> + Send + Sync>,
);
type Zona = (Area, Vec<String>);
type Pantalla = (
    Arc<dyn Fn(&ScreenView<'_>) -> Vec<Area> + Send + Sync>,
    Arc<dyn Fn(&ScreenView<'_>, [f32; 2]) -> Vec<Zona> + Send + Sync>,
    Arc<dyn Fn(&ScreenView<'_>, [f32; 2]) -> Option<Ingrediente> + Send + Sync>,
    Arc<dyn Fn(&ScreenView<'_>, &Ingrediente) -> Vec<Area> + Send + Sync>,
    Arc<dyn Fn(&mut dyn ClientHost, usize, &Ingrediente) + Send + Sync>,
);

/// Todo lo que un complemento registra.
pub type Recogido = (
    [Vec<(String, Subtipo)>; 2],
    (Vec<Clase>, Vec<Ingrediente>),
    Vec<Ingrediente>,
    Vec<(Ingrediente, Vec<String>)>,
    Vec<Categoria>,
    Vec<(String, Vec<Receta>)>,
    Vec<(String, Vec<Ingrediente>)>,
    Vec<Traspaso>,
    Vec<(String, Vec<Pantalla>)>,
    Vec<(String, Vec<Zona>)>,
    Arc<dyn Fn(bool) + Send + Sync>,
);

/// Nombre del complemento y lo que reúne todo lo que registra.
pub type Oferta = (String, Arc<dyn Fn(&dyn ClientHost) -> Recogido + Send + Sync>);
