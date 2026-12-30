//! Solo lleva reglas en `data/prueba_reglas/puente/reglas/`. Mod inventado (CC0).
use mod_api::Hooks;

#[derive(Default)]
struct Reglas;

#[mod_api::sunrise_mod]
impl Hooks for Reglas {}
