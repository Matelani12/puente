//! El núcleo del puente: lee anuncios, reparte datos, funciones y avisos.
//! No sabe de qué tratan. Nunca llama a otro mod con el cerrojo puesto.
pub mod puro;

use mod_api::ServerHost;
use puro::{Anuncio, Entrada, Excepciones, Nivel, Peticion, Version};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

pub type Puerta = Arc<dyn Fn(&mut dyn ServerHost, &str, &str) -> Result<String, String> + Send + Sync>;

const LISTO: &str = "puente:listo";
const INCIDENTES: usize = 20;

struct Estado {
    listo: bool,
    mods: BTreeMap<String, (Anuncio, Puerta)>,
    rechazados: BTreeMap<String, String>,
    /// Los que estaban apagados al abrir el mundo: se les pregunta si se encienden.
    dormidos: BTreeMap<String, Puerta>,
    exc: Excepciones,
    archivos: Vec<PathBuf>,
    fallos_de_archivo: Vec<String>,
    /// Sube con cada cambio; nunca vuelve atrás.
    reloj: u64,
    /// Desde cuándo vale todo, y desde cuándo cada tipo.
    base: u64,
    generaciones: BTreeMap<String, u64>,
    copia: BTreeMap<(String, Version), Vec<Entrada>>,
    incidentes: VecDeque<String>,
}

static ESTADO: Mutex<Estado> = Mutex::new(Estado {
    listo: false,
    mods: BTreeMap::new(),
    rechazados: BTreeMap::new(),
    dormidos: BTreeMap::new(),
    exc: Excepciones::VACIAS,
    archivos: Vec::new(),
    fallos_de_archivo: Vec::new(),
    reloj: 0,
    base: 0,
    generaciones: BTreeMap::new(),
    copia: BTreeMap::new(),
    incidentes: VecDeque::new(),
});

fn estado() -> MutexGuard<'static, Estado> {
    ESTADO.lock().unwrap_or_else(|e| e.into_inner())
}

impl Estado {
    fn generacion(&self, tipo: &str) -> u64 {
        self.generaciones.get(tipo).copied().unwrap_or(0).max(self.base)
    }

    fn olvidar_todo(&mut self) {
        self.reloj += 1;
        self.base = self.reloj;
        self.copia.clear();
    }

    fn leer_excepciones(&mut self) {
        self.exc = Excepciones::default();
        self.fallos_de_archivo.clear();
        for archivo in &self.archivos {
            let fallo = match std::fs::read_to_string(archivo) {
                Ok(texto) => match self.exc.sumar(&texto) {
                    Ok(()) => continue,
                    Err(e) => e,
                },
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => e.to_string(),
            };
            let nombre = archivo.file_name().unwrap_or_default().to_string_lossy();
            let linea = format!("{nombre}: {fallo}");
            log::warn!("puente: {linea}");
            self.fallos_de_archivo.push(linea);
        }
    }

    fn anotar(&mut self, linea: String) {
        log::warn!("puente: {linea}");
        if !self.incidentes.contains(&linea) {
            if self.incidentes.len() == INCIDENTES {
                self.incidentes.pop_front();
            }
            self.incidentes.push_back(linea);
        }
    }

    /// Los mods admitidos que el usuario no ha apagado.
    fn vivos(&self) -> impl Iterator<Item = (&String, &(Anuncio, Puerta))> {
        self.mods.iter().filter(|(id, _)| !self.exc.apaga_mod(id))
    }
}

/// Una llamada a otro mod, contenida: ni su error ni su panic pasan de aquí.
fn llamar(host: &mut dyn ServerHost, puerta: &Puerta, op: &str, entrada: &str) -> Result<String, String> {
    let _nivel = Nivel::abrir()?;
    catch_unwind(AssertUnwindSafe(|| puerta(host, op, entrada))).unwrap_or_else(|carga| {
        let texto = carga
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| carga.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        Err(format!("panic: {texto}"))
    })
}

fn llamar_json(host: &mut dyn ServerHost, puerta: &Puerta, op: &str, entrada: &str) -> Result<(String, Value), String> {
    let texto = llamar(host, puerta, op, entrada)?;
    let valor = serde_json::from_str(&texto).map_err(|_| "la respuesta no es JSON".to_owned())?;
    Ok((texto, valor))
}

/// Lee los anuncios y avisa de que ya se pueden pedir datos.
pub fn arrancar(host: &mut dyn ServerHost, proveedores: Vec<(String, Puerta)>, archivos: Vec<PathBuf>) {
    let exc = {
        let mut e = estado();
        e.listo = false;
        e.mods.clear();
        e.rechazados.clear();
        e.dormidos.clear();
        e.incidentes.clear();
        e.archivos = archivos;
        e.leer_excepciones();
        e.olvidar_todo();
        e.exc.clone()
    };
    for (id, puerta) in proveedores {
        if exc.apaga_mod(&id) {
            log::info!("puente: {id}: apagado por las excepciones");
            let mut e = estado();
            e.rechazados.insert(id.clone(), "apagado por las excepciones".to_owned());
            e.dormidos.insert(id, puerta);
        } else {
            admitir(host, id, puerta);
        }
    }
    estado().listo = true;
    avisar_listo(host, None);
}

fn admitir(host: &mut dyn ServerHost, id: String, puerta: Puerta) {
    let anuncio = llamar(host, &puerta, "anuncio", "{}").and_then(|texto| puro::leer_anuncio(&id, &texto));
    let mut e = estado();
    match anuncio {
        Ok(anuncio) => {
            log::info!("puente: aceptado {id} {}", anuncio.version);
            e.rechazados.remove(&id);
            e.mods.insert(id, (anuncio, puerta));
        }
        Err(motivo) => {
            log::warn!("puente: rechazado {id}: {motivo}");
            e.rechazados.insert(id, motivo);
        }
    }
}

/// Al empezar un turno: los que estaban apagados al abrir el mundo y ya no lo están entran ahora.
pub fn pulso(host: &mut dyn ServerHost) {
    let despiertan: BTreeMap<String, Puerta> = {
        let mut e = estado();
        if !e.listo || e.dormidos.is_empty() {
            return;
        }
        let (siguen, despiertan) = std::mem::take(&mut e.dormidos).into_iter().partition(|(id, _)| e.exc.apaga_mod(id));
        e.dormidos = siguen;
        despiertan
    };
    if despiertan.is_empty() {
        return;
    }
    let ids: Vec<String> = despiertan.keys().cloned().collect();
    for (id, puerta) in despiertan {
        admitir(host, id, puerta);
    }
    estado().olvidar_todo();
    avisar_listo(host, Some(&ids));
}

/// A todos, o solo a los que acaban de entrar.
fn avisar_listo(host: &mut dyn ServerHost, solo: Option<&[String]>) {
    let destinos: Vec<(String, Puerta, bool)> = {
        let e = estado();
        e.vivos().filter(|(id, _)| solo.is_none_or(|s| s.contains(id))).map(|(id, (a, p))| (id.clone(), p.clone(), a.escucha.iter().any(|t| t == LISTO))).collect()
    };
    let aviso = json!({"tipo": LISTO, "origen": "puente", "valor": {"contrato": [puro::CONTRATO.0, puro::CONTRATO.1]}}).to_string();
    for (id, puerta, escucha) in destinos {
        // Solo `anuncio` es obligatoria: quien no escucha puede no saber de avisos.
        if let Err(error) = llamar(host, &puerta, "aviso", &aviso)
            && escucha
        {
            estado().anotar(format!("{id} falló al avisarle: {error}"));
        }
    }
}

/// El juego recargó sus datos: nada copiado vale y las excepciones se releen.
pub fn recargar() {
    log::info!("puente: el juego recargó sus datos");
    let mut e = estado();
    e.incidentes.clear();
    e.leer_excepciones();
    e.olvidar_todo();
}

pub fn parar() {
    let mut e = estado();
    e.listo = false;
    e.mods.clear();
    e.rechazados.clear();
    e.dormidos.clear();
    e.incidentes.clear();
    e.olvidar_todo();
}

/// Hasta cuándo vale lo que se haya leído de esos tipos; nada si aún no se puede leer.
pub fn generacion(tipos: &[&str]) -> Option<u64> {
    let e = estado();
    e.listo.then(|| tipos.iter().map(|t| e.generacion(t)).max().unwrap_or(e.base))
}

/// Si hay un mundo de aquí abierto y todos los mods ya respondieron.
pub fn listo() -> bool {
    estado().listo
}

/// Los mods que hablan con el puente por su puerta.
pub fn aceptados() -> std::collections::BTreeSet<String> {
    mods()["aceptados"].as_array().into_iter().flatten().filter_map(|a| a["mod"].as_str().map(str::to_owned)).collect()
}

pub fn mod_apagado(id: &str) -> bool {
    estado().exc.apaga_mod(id)
}

/// Si el usuario apagó ese tipo.
pub fn apagado(tipo: &str) -> bool {
    estado().exc.apaga_tipo(tipo)
}

/// Un fallo que contar en `/puente`.
pub fn anotar(linea: String) {
    estado().anotar(linea);
}

/// La puerta `puente:puerta`.
pub fn puerta(host: &mut dyn ServerHost, op: &str, entrada: &str) -> Result<String, String> {
    // Lo que esta petición provoque comparte una sola cuenta de llamadas.
    let _peticion = Peticion::abrir();
    let v: Value = serde_json::from_str(entrada).map_err(|_| "la petición no es JSON".to_owned())?;
    let texto = |campo: &str| v.get(campo).and_then(Value::as_str).ok_or_else(|| format!("falta «{campo}»"));
    let version = || Version::leer(v.get("version")).ok_or_else(|| "falta «version»".to_owned());
    match op {
        "mods" => Ok(mods().to_string()),
        "cambio" => {
            let tipo = texto("tipo")?;
            let mut e = estado();
            e.reloj += 1;
            let reloj = e.reloj;
            e.generaciones.insert(tipo.to_owned(), reloj);
            e.copia.retain(|(t, _), _| t != tipo);
            Ok(json!({"generacion": reloj}).to_string())
        }
        "datos" => datos(host, texto("tipo")?, version()?),
        "servicio" => {
            let args = v.get("args").cloned().unwrap_or(Value::Null);
            let origen = v.get("origen").and_then(Value::as_str);
            servicio(host, texto("nombre")?, texto("firma")?, version()?, args, origen)
        }
        "avisar" => {
            let valor = v.get("valor").cloned().unwrap_or(Value::Null);
            avisar(host, texto("tipo")?, texto("origen")?, valor)
        }
        _ => Err(format!("el puente no conoce la operación «{op}»")),
    }
}

fn exigir_listo(e: &Estado) -> Result<(), String> {
    if e.listo { Ok(()) } else { Err(format!("el puente aún no está listo: espera el aviso {LISTO}")) }
}

fn mods() -> Value {
    let e = estado();
    let aceptados: Vec<Value> = e
        .vivos()
        .map(|(id, (a, _))| {
            json!({
                "mod": id,
                "version": a.version,
                "datos": a.datos.iter().map(|(t, v)| json!({"tipo": t, "version": [v.0, v.1]})).collect::<Vec<_>>(),
                "servicios": a.servicios.iter().map(|s| json!({"nombre": s.nombre, "firma": s.firma, "version": [s.version.0, s.version.1]})).collect::<Vec<_>>(),
                "escucha": a.escucha,
            })
        })
        .collect();
    let mut rechazados = e.rechazados.clone();
    for id in e.mods.keys().filter(|id| e.exc.apaga_mod(id)) {
        rechazados.insert(id.clone(), "apagado por las excepciones".to_owned());
    }
    let rechazados: Vec<Value> = rechazados.into_iter().map(|(m, motivo)| json!({"mod": m, "motivo": motivo})).collect();
    json!({"aceptados": aceptados, "rechazados": rechazados, "incidentes": e.incidentes, "archivos": e.fallos_de_archivo, "preferencia": e.exc.preferencia()})
}

fn datos(host: &mut dyn ServerHost, tipo: &str, pedida: Version) -> Result<String, String> {
    let clave = (tipo.to_owned(), pedida);
    let (generacion, copia, ofertas) = {
        let mut e = estado();
        exigir_listo(&e)?;
        let generacion = e.generacion(tipo);
        if e.exc.apaga_tipo(tipo) {
            return Ok(json!({"generacion": generacion, "completas": true, "entradas": []}).to_string());
        }
        let copia = e.copia.get(&clave).cloned();
        let mut ofertas = Vec::new();
        let mut viejos = Vec::new();
        if copia.is_none() {
            for (id, (a, p)) in e.vivos() {
                let Some((_, ofrecida)) = a.datos.iter().find(|(t, _)| t == tipo) else { continue };
                if ofrecida.sirve(pedida) {
                    ofertas.push((id.clone(), p.clone()));
                } else {
                    viejos.push(format!("{id} ofrece {tipo} {ofrecida}; se pidió {pedida}"));
                }
            }
        }
        viejos.into_iter().for_each(|linea| e.anotar(linea));
        (generacion, copia, ofertas)
    };
    let (entradas, completas) = match copia {
        Some(entradas) => (entradas, true),
        None => {
            let peticion = json!({"tipo": tipo}).to_string();
            let mut todas = Vec::new();
            let mut completas = true;
            for (id, puerta) in ofertas {
                match llamar_json(host, &puerta, "datos", &peticion).and_then(|(_, v)| puro::leer_entradas(&id, &v)) {
                    Ok(entradas) => todas.extend(entradas),
                    Err(error) => {
                        completas = false;
                        estado().anotar(format!("{id} falló en datos de {tipo}: {error}"));
                    }
                }
            }
            let mut e = estado();
            // Si algo falló o cambió mientras tanto, no se guarda.
            if completas && e.generacion(tipo) == generacion {
                e.copia.insert(clave, todas.clone());
            }
            (todas, completas)
        }
    };
    let e = estado();
    let mut entradas: Vec<Entrada> =
        entradas.into_iter().filter(|x| !e.exc.apaga_mod(&x.origen) && !e.exc.apaga_entrada(tipo, x)).collect();
    puro::ordenar(&mut entradas, &e.exc);
    let entradas: Vec<Value> = entradas.into_iter().map(|x| json!({"origen": x.origen, "id": x.id, "valor": x.valor})).collect();
    Ok(json!({"generacion": generacion, "completas": completas, "entradas": entradas}).to_string())
}

fn servicio(
    host: &mut dyn ServerHost,
    nombre: &str,
    firma: &str,
    pedida: Version,
    args: Value,
    origen: Option<&str>,
) -> Result<String, String> {
    let quien = origen.unwrap_or("quien llama");
    let (id, puerta) = {
        let mut e = estado();
        exigir_listo(&e)?;
        if e.exc.apaga_tipo(nombre) {
            return Err(format!("{nombre} está apagado por las excepciones"));
        }
        let ofertas: Vec<_> = e
            .vivos()
            .flat_map(|(id, (a, p))| a.servicios.iter().filter(|s| s.nombre == nombre).map(move |s| (id, s, p)))
            .collect();
        if ofertas.is_empty() {
            return Err(format!("nadie ofrece {nombre}"));
        }
        let elegida = ofertas
            .iter()
            .filter(|(_, s, _)| s.firma == firma && s.version.sirve(pedida))
            .min_by_key(|(id, _, _)| e.exc.puesto(id))
            .map(|(id, _, p)| ((*id).clone(), (*p).clone()));
        match elegida {
            Some(x) => x,
            None => {
                let ofrecen: Vec<String> =
                    ofertas.iter().map(|(id, s, _)| format!("{id} ofrece {} v{}", s.firma, s.version)).collect();
                let linea = format!("{quien} y {} no se entienden en {nombre}: pide {firma} v{pedida}; {}", ofertas[0].0, ofrecen.join(", "));
                e.anotar(linea.clone());
                return Err(linea);
            }
        }
    };
    let peticion = json!({"nombre": nombre, "args": args}).to_string();
    llamar_json(host, &puerta, "servicio", &peticion).map(|(texto, _)| texto).map_err(|error| {
        let linea = format!("{id} falló en {nombre}: {error}");
        estado().anotar(linea.clone());
        linea
    })
}

fn avisar(host: &mut dyn ServerHost, tipo: &str, origen: &str, valor: Value) -> Result<String, String> {
    let destinos: Vec<(String, Puerta)> = {
        let e = estado();
        exigir_listo(&e)?;
        if e.exc.apaga_tipo(tipo) || e.exc.apaga_mod(origen) {
            Vec::new()
        } else {
            e.vivos()
                .filter(|(id, (a, _))| *id != origen && a.escucha.iter().any(|t| t == tipo))
                .map(|(id, (_, p))| (id.clone(), p.clone()))
                .collect()
        }
    };
    let aviso = json!({"tipo": tipo, "origen": origen, "valor": valor}).to_string();
    let mut llegaron = 0;
    let mut fallaron = Vec::new();
    for (id, puerta) in destinos {
        match llamar(host, &puerta, "aviso", &aviso) {
            Ok(_) => llegaron += 1,
            Err(error) => {
                estado().anotar(format!("{id} falló con el aviso {tipo}: {error}"));
                fallaron.push(json!({"mod": id, "error": error}));
            }
        }
    }
    Ok(json!({"llegaron": llegaron, "fallaron": fallaron}).to_string())
}

/// Lo que imprime `/puente`, en líneas cortas.
pub fn informe() -> Vec<String> {
    let v = mods();
    let lista = |campo: &str| v[campo].as_array().cloned().unwrap_or_default();
    let (aceptados, rechazados) = (lista("aceptados"), lista("rechazados"));
    let texto = |v: &Value| v.as_str().unwrap_or("?").to_owned();
    let mut tipos = std::collections::BTreeSet::new();
    let mut funciones = std::collections::BTreeSet::new();
    for a in &aceptados {
        for d in a["datos"].as_array().into_iter().flatten() {
            tipos.insert(texto(&d["tipo"]));
        }
        for s in a["servicios"].as_array().into_iter().flatten() {
            funciones.insert(texto(&s["nombre"]));
        }
    }
    // Lo principal va al final: es lo que se ve sin subir por el chat.
    let incidentes = lista("incidentes");
    let mut lineas = vec![format!("Fallos anotados: {}", incidentes.len())];
    lineas.extend(incidentes.iter().map(|x| format!(" {}", texto(x))));
    lineas.push(format!("Funciones: {}", funciones.len()));
    lineas.extend(funciones.into_iter().map(|t| format!(" {t}")));
    lineas.push(format!("Tipos de datos: {}", tipos.len()));
    lineas.extend(tipos.into_iter().map(|t| format!(" {t}")));
    lineas.extend(lista("archivos").iter().map(|x| format!("Excepciones mal: {}", texto(x))));
    lineas.push(format!("Mods: {} ({} sí, {} no)", aceptados.len() + rechazados.len(), aceptados.len(), rechazados.len()));
    lineas.extend(aceptados.iter().map(|a| format!("Sí: {} {}", texto(&a["mod"]), texto(&a["version"]))));
    lineas.extend(rechazados.iter().map(|r| format!("No: {}: {}", texto(&r["mod"]), texto(&r["motivo"]))));
    lineas
}
