//! Módulo aparte, fuera del núcleo: un solo complemento de JEI, `puente:jei_plugin_v1`,
//! que enseña las recetas que cualquier mod deja en `<su id>:recetas_v1` (CONTRATO.md).
//! Sin JEI no hace nada. No nombra ningún mod ni ninguna mecánica.
pub mod conexiones;
mod datos;
pub mod textos;
mod tipos;

use crate::nucleo::puro::{Entrada, Excepciones};
use datos::{Cosa, Declarada, Huella, Parte};
use mod_api::serde_json::{self, Value};
use mod_api::{ClientHost, DrawContext, FluidStack, Host, HostRegistries, Identifier, Ingredient, ItemStack, PackType, Registrar, RegistryKey, RegistryOptions, TagMembers, Text};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::ControlFlow;
use std::sync::{Arc, OnceLock};
use tipos::*;

const OFERTA: RegistryKey<Oferta> = RegistryKey::new("puente:jei_plugin_v1");
const TIPO: &str = "puente:recetas";
const VANILLA: [&str; 8] = [
    "minecraft:crafting",
    "minecraft:smelting",
    "minecraft:blasting",
    "minecraft:smoking",
    "minecraft:campfire_cooking",
    "minecraft:stonecutting",
    "minecraft:smithing",
    "minecraft:brewing",
];

pub fn publicar(r: &mut dyn Registrar) {
    r.declare_registry(OFERTA, RegistryOptions::new());
    r.register_entry(OFERTA, "puente:plugin", ("puente:recetas".to_owned(), Arc::new(recoger)));
}

fn item(host: &dyn Host, id: &str) -> Option<ItemStack> {
    host.item_key(&Identifier::parse(id).ok()?).map(ItemStack::of)
}

fn de_etiqueta(host: &dyn Host, id: &str) -> Vec<ItemStack> {
    let json = Value::String(format!("#{id}")).to_string();
    match host.recipe_ingredient(&json) {
        Ok(Some(ingrediente)) => aceptados(host, &ingrediente),
        _ => Vec::new(),
    }
}

fn aceptados(host: &dyn Host, ingrediente: &Ingredient) -> Vec<ItemStack> {
    match ingrediente.item_keys(host) {
        Ok(claves) => claves.iter().copied().map(ItemStack::of).collect(),
        Err(_) => ingrediente.order.iter().filter_map(|id| item(host, id)).collect(),
    }
}

/// Los ingredientes de una parte, con su cantidad; error si el juego no conoce nada.
fn resolver(host: &dyn Host, parte: &Parte) -> Result<Vec<Ingrediente>, String> {
    let pilas = match &parte.cosa {
        Cosa::Fluido(id) => {
            let clave = host.fluid_key(id).ok_or_else(|| format!("no existe el fluido {id}"))?;
            return Ok(vec![(None, Some(FluidStack::new(clave, parte.cantidad)), None)]);
        }
        Cosa::Item(id) => vec![item(host, id).ok_or_else(|| format!("no existe el objeto {id}"))?],
        Cosa::Etiqueta(id) => {
            let pilas = de_etiqueta(host, id);
            if pilas.is_empty() {
                return Err(format!("la etiqueta {id} no existe o está vacía"));
            }
            pilas
        }
    };
    let con_cantidad = pilas.into_iter().map(|mut pila| {
        let _ = pila.set_count(parte.cantidad);
        (Some(pila), None, None)
    });
    Ok(con_cantidad.collect())
}

fn nombre(host: &dyn Host, pila: &ItemStack) -> Option<String> {
    Some(format!("item:{}", pila.item().id(host)?))
}

/// Nombres para comparar recetas: `item:…` y `fluid:…`, con las etiquetas abiertas.
fn ver(host: &dyn Host, id: &str, etiqueta: bool) -> Vec<String> {
    let Ok(ident) = Identifier::parse(id) else { return Vec::new() };
    if etiqueta {
        let objetos: Vec<String> = de_etiqueta(host, id).iter().filter_map(|p| nombre(host, p)).collect();
        if !objetos.is_empty() {
            return objetos;
        }
        let tags = host.tags();
        return match tags.key(&ident).map(|k| tags.fluids(k.typed())) {
            Some(TagMembers::Members(fluidos)) => fluidos
                .into_iter()
                .filter_map(|f| Some(format!("fluid:{}", f.id(host)?)))
                .collect(),
            _ => Vec::new(),
        };
    }
    let mut nombres = Vec::new();
    if host.item_key(&ident).is_some() {
        nombres.push(format!("item:{ident}"));
    } else if host.fluid_key(id).is_some() {
        nombres.push(format!("fluid:{ident}"));
    }
    nombres
}

fn huella_declarada(host: &dyn Host, receta: &Declarada) -> Huella {
    let lado = |partes: &[Parte]| -> BTreeSet<String> {
        partes
            .iter()
            .flat_map(|p| match &p.cosa {
                Cosa::Item(id) | Cosa::Fluido(id) => ver(host, id, false),
                Cosa::Etiqueta(id) => ver(host, id, true),
            })
            .collect()
    };
    Huella { toma: lado(&receta.entradas), da: lado(&receta.salidas) }
}

/// Las huellas de las recetas que JEI ya puede leer: vanilla y los tipos de cada mod.
fn huellas(host: &dyn Host) -> BTreeSet<Huella> {
    let mut tipos: BTreeSet<String> = VANILLA.iter().map(|t| (*t).to_owned()).collect();
    let _ = host.visit_registry_entries("minecraft:recipe_type", &mut |id| {
        tipos.insert(id.to_owned());
        ControlFlow::Continue(())
    });
    // Como JEI: también los tipos que solo se conocen por los archivos de otros mods.
    for archivo in host.list_resources(PackType::ServerData, "recipe", ".json") {
        if archivo.to_string().starts_with("minecraft:") {
            continue;
        }
        let json = host
            .open_resource(PackType::ServerData, &archivo)
            .ok()
            .flatten()
            .and_then(|lector| serde_json::from_reader::<_, Value>(lector).ok());
        if let Some(tipo) = json.as_ref().and_then(|j| j.get("type")?.as_str()) {
            tipos.insert(if tipo.contains(':') { tipo.to_owned() } else { format!("minecraft:{tipo}") });
        }
    }
    let mut todas = BTreeSet::new();
    for tipo in tipos {
        for receta in host.recipes_of_type(&tipo).iter() {
            todas.insert(if receta.results.is_empty() {
                datos::huella_json(receta.json.as_ref(), &|id, tag| ver(host, id, tag))
            } else {
                Huella {
                    toma: receta
                        .ingredients
                        .iter()
                        .flat_map(|i| aceptados(host, i))
                        .filter_map(|p| nombre(host, &p))
                        .collect(),
                    da: receta.results.iter().filter_map(|p| nombre(host, p)).collect(),
                }
            });
        }
    }
    todas
}

fn excepciones(host: &dyn ClientHost) -> Excepciones {
    let mut exc = Excepciones::VACIAS;
    for ruta in [
        host.config_dir().join("puente").join("excepciones.json"),
        host.instance_dir().join("sunrise-mods").join("puente-excepciones.json"),
    ] {
        if let Ok(texto) = std::fs::read_to_string(&ruta)
            && let Err(error) = exc.sumar(&texto)
        {
            log::warn!("puente: {}: {error}", ruta.display());
        }
    }
    exc
}

/// Lo ya comprobado de una receta, listo para dibujar.
struct Lista {
    entradas: Vec<(Vec<Ingrediente>, Option<f64>)>,
    salidas: Vec<(Vec<Ingrediente>, Option<f64>)>,
}

/// Las recetas declaradas que se pueden enseñar, por (estación, título).
fn declaradas(host: &dyn ClientHost) -> BTreeMap<(String, String), Vec<(String, Arc<Lista>)>> {
    static MODS: OnceLock<Vec<(String, &'static str)>> = OnceLock::new();
    let mods = MODS.get_or_init(|| {
        let mut ids: Vec<String> = host.mods().ids().map(str::to_owned).collect();
        ids.sort();
        ids.into_iter()
            .map(|id| {
                let registro = &*Box::leak(format!("{id}:recetas_v1").into_boxed_str());
                (id, registro)
            })
            .collect()
    });
    let exc = excepciones(host);
    let mut ya: Option<BTreeSet<Huella>> = None;
    let mut grupos = BTreeMap::new();
    // Al entrar, el cliente puede no tener aún las etiquetas; JEI vuelve a preguntar
    // cuando llegan las recetas, y entonces se lee todo.
    if exc.apaga_tipo(TIPO) || de_etiqueta(host, "minecraft:planks").is_empty() {
        return grupos;
    }
    for (mod_id, registro) in mods {
        if !host.on(mod_id) || exc.apaga_mod(mod_id) {
            continue;
        }
        let Some(registro) = host.registry(RegistryKey::<String>::new(registro)) else { continue };
        let mut entradas: Vec<(String, &String)> = registro.iter().map(|(_, id, v)| (id.to_string(), v)).collect();
        entradas.sort();
        if entradas.len() > datos::MAX_POR_MOD {
            log::warn!("puente: {mod_id}: solo se leen {} de {} recetas", datos::MAX_POR_MOD, entradas.len());
            entradas.truncate(datos::MAX_POR_MOD);
        }
        for (id, texto) in entradas {
            let entrada = Entrada { origen: mod_id.clone(), id: id.clone(), valor: Default::default() };
            if exc.apaga_entrada(TIPO, &entrada) {
                continue;
            }
            let lista = datos::leer(texto).and_then(|receta| {
                let lado = |partes: &[Parte]| -> Result<Vec<_>, String> {
                    partes.iter().map(|p| Ok((resolver(host, p)?, p.probabilidad))).collect()
                };
                let lista = Lista { entradas: lado(&receta.entradas)?, salidas: lado(&receta.salidas)? };
                if item(host, &receta.estacion).is_none() {
                    return Err(format!("no existe la estación {}", receta.estacion));
                }
                Ok((receta, lista))
            });
            match lista {
                Err(motivo) => log::warn!("puente: receta ignorada {id} de {mod_id}: {motivo}"),
                Ok((receta, lista)) => {
                    if ya.get_or_insert_with(|| huellas(host)).contains(&huella_declarada(host, &receta)) {
                        log::info!("puente: receta {id} de {mod_id} no se repite: JEI ya enseña una igual");
                        continue;
                    }
                    grupos
                        .entry((receta.estacion, receta.titulo))
                        .or_insert_with(Vec::new)
                        .push((id, Arc::new(lista)));
                }
            }
        }
    }
    grupos
}

/// Columnas y filas de un lado.
fn rejilla(n: usize) -> (i32, i32) {
    let columnas = n.clamp(1, 4) as i32;
    (columnas, (n as i32 + columnas - 1) / columnas)
}

const FLECHA: i32 = 34;

fn categoria(tipo: String, titulo: String, estacion: Option<ItemStack>, recetas: &[(String, Arc<Lista>)]) -> Categoria {
    let mayor = |lado: fn(&Lista) -> usize| recetas.iter().map(|(_, r)| rejilla(lado(r))).fold((1, 1), |a, b| (a.0.max(b.0), a.1.max(b.1)));
    let (entran, salen) = (mayor(|r| r.entradas.len()), mayor(|r| r.salidas.len()));
    let ancho = ((entran.0 + salen.0) * 18 + FLECHA).max(100);
    let alto = entran.1.max(salen.1) * 18;
    let margen = (ancho - (entran.0 + salen.0) * 18 - FLECHA) / 2;
    let inicio_salidas = margen + entran.0 * 18 + FLECHA;
    let flecha = margen + entran.0 * 18 + 5;
    (
        (
            tipo,
            Text::translate_with_fallback(titulo.clone(), titulo, Vec::new()),
            [ancho, alto],
            estacion.map(|pila| (None, Some((Some(pila), None, None)))),
            true,
        ),
        Arc::new(move |receta, _| {
            let mut huecos: Vec<Hueco> = Vec::new();
            if let Some(lista) = receta.1.downcast_ref::<Arc<Lista>>() {
                for (papel, partes, desde) in [(0u8, &lista.entradas, margen), (1, &lista.salidas, inicio_salidas)] {
                    let (columnas, filas) = rejilla(partes.len());
                    for (i, (ingredientes, probabilidad)) in partes.iter().enumerate() {
                        let x = desde + (i as i32 % columnas) * 18 + 1;
                        let y = (alto - filas * 18) / 2 + (i as i32 / columnas) * 18 + 1;
                        let ayuda = probabilidad
                            .filter(|p| *p < 1.0)
                            .map(|p| Text::literal(format!("{}%", (p * 10000.0).round() / 100.0)));
                        huecos.push((papel, [x, y, 16, 16], ingredientes.clone(), None, ayuda.into_iter().collect(), [true, false], 0));
                    }
                }
            }
            (huecos, Vec::new(), None, None, Vec::new())
        }),
        Arc::new(move |_, _, lienzo: &mut dyn DrawContext, [x, y], _, _| {
            lienzo.text("→", [x + (flecha + 8) as f32, y + (alto / 2 - 4) as f32], 0xff40_4040, false);
        }),
        Arc::new(|_, _, _| Vec::new()),
        Arc::new(|_, _, _| {}),
        Arc::new(|_| false),
        Arc::new(|_, _| None),
        Arc::new(|_, _| true),
    )
}

fn recoger(host: &dyn ClientHost) -> Recogido {
    let mut categorias = Vec::new();
    let mut recetas = Vec::new();
    let mut estaciones = Vec::new();
    for (n, ((estacion, titulo), mut lista)) in declaradas(host).into_iter().enumerate() {
        lista.sort_by(|a, b| a.0.cmp(&b.0));
        let tipo = format!("puente:recetas/{n}/{}", estacion.replace(':', "."));
        let pila = item(host, &estacion);
        categorias.push(categoria(tipo.clone(), titulo, pila.clone(), &lista));
        if let Some(pila) = pila {
            estaciones.push((tipo.clone(), vec![(Some(pila), None, None)]));
        }
        let cargas = lista.into_iter().map(|(id, r)| (Some(id), Arc::new(r) as Carga));
        recetas.push((tipo, cargas.collect()));
    }
    conexiones::anadir(host, &excepciones(host), &mut categorias, &mut recetas, &mut estaciones);
    (
        [Vec::new(), Vec::new()],
        (Vec::new(), Vec::new()),
        Vec::new(),
        Vec::new(),
        categorias,
        recetas,
        estaciones,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Arc::new(|_| {}),
    )
}
