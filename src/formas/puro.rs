//! Lógica pura de las formas comunes y las reglas: leerlas, comprobarlas y hacer sus
//! cuentas. No usa la API del juego, para poder probarla aparte (ver CONTRATO.md).
use crate::idioma::segun;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const RECURSO: &str = "puente:recurso";
pub const VALOR_JUGADOR: &str = "puente:valor_jugador";
pub const ESTADO_LUGAR: &str = "puente:estado_lugar";
pub const VALOR_OBJETO: &str = "puente:valor_objeto";
pub const SUCESO: &str = "puente:suceso";
pub const FORMAS: [&str; 5] = [RECURSO, VALOR_JUGADOR, ESTADO_LUGAR, VALOR_OBJETO, SUCESO];

/// La mayor cantidad que se acepta en una cuenta.
pub const TOPE: i64 = 1_000_000_000;
/// Reglas que caben en total, y cosas en cada regla.
pub const REGLAS: usize = 1000;
const PARTES: usize = 16;

/// Dónde vive una cantidad: en el jugador o en una posición del mundo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Donde {
    Jugador,
    Lugar,
}

/// Algo que se puede leer y sumar: un recurso, un valor del jugador o un estado de un lugar.
#[derive(Clone, Debug, PartialEq)]
pub struct Cantidad {
    pub titulo: String,
    /// Un recurso se gasta y se guarda; los demás solo suben y bajan.
    pub recurso: bool,
    pub donde: Donde,
    pub servicio: String,
    /// La lee y la cambia el puente, sin preguntar al mod.
    pub adaptador: Option<Adaptador>,
}

/// Quién guarda el número de un adaptador.
#[derive(Clone, Debug, PartialEq)]
pub enum Origen {
    /// Uno de estos bloques.
    Bloques(Vec<String>),
    /// Los datos sueltos que los mods dejan en cada jugador.
    Jugador,
    /// Un marcador (`/scoreboard`); su nombre es el dato.
    Marcador,
}

/// En qué dato guardado de un bloque o de un jugador está una cantidad.
#[derive(Clone, Debug, PartialEq)]
pub struct Adaptador {
    pub de: Origen,
    /// Nombres de dentro afuera: `a.b` es `b` dentro de `a`.
    pub dato: Vec<String>,
    pub max: Option<i64>,
    /// Lo que cuenta si el bloque aún no guardó el dato; sin esto, ahí no hay.
    pub si_falta: Option<i64>,
}

impl Adaptador {
    pub fn bloques(&self) -> &[String] {
        if let Origen::Bloques(b) = &self.de { b } else { &[] }
    }

    /// El mismo dato de un mismo dueño.
    pub fn choca(&self, otro: &Adaptador) -> bool {
        let mismo = match &self.de {
            Origen::Bloques(b) => b.iter().any(|b| otro.bloques().contains(b)),
            de => *de == otro.de,
        };
        mismo && self.dato == otro.dato
    }

    /// El dato, como se escribe en el archivo.
    pub fn camino(&self) -> String {
        self.dato.join(".")
    }

    /// Lo que de verdad se puede sumar o quitar. Quien ya pasaba del máximo no pierde al sumarle.
    pub fn cabe(&self, hay: i64, n: i64) -> i64 {
        if n > 0 { n.min(self.max.unwrap_or(TOPE).saturating_sub(hay)).max(0) } else { n.max(-hay.max(0)) }
    }
}

/// Un número como lo escribe la orden `/data`: `5b`, `12`, `1.5f`. Conserva su tipo.
#[derive(Clone, Debug, PartialEq)]
pub struct Numero {
    pub valor: f64,
    /// `b`, `s`, `L`, `f`, `d`, o nada si es un entero normal.
    tipo: Option<char>,
}

impl Numero {
    pub fn entero(n: i64) -> Numero {
        Numero { valor: n as f64, tipo: None }
    }

    pub fn con_tipo(valor: f64, tipo: Option<char>) -> Numero {
        Numero { valor, tipo }
    }

    pub fn leer(t: &str) -> Option<Numero> {
        let t = t.trim();
        let tipo = t.chars().last().filter(|c| "bsLfd".contains(*c));
        let cifras = &t[..t.len() - tipo.map_or(0, char::len_utf8)];
        if !cifras.starts_with(|c: char| c == '-' || c.is_ascii_digit()) {
            return None;
        }
        let valor: f64 = cifras.parse().ok().filter(|n: &f64| n.is_finite())?;
        Some(Numero { valor, tipo })
    }

    /// `None` si no cabe en su tipo.
    pub fn mas(&self, n: i64) -> Option<Numero> {
        let valor = self.valor + n as f64;
        let tope = match self.tipo {
            Some('b') => f64::from(i8::MAX),
            Some('s') => f64::from(i16::MAX),
            None => f64::from(i32::MAX),
            // Más allá, un decimal ya no cuenta de uno en uno.
            Some('f') => 16_777_216.0,
            _ => 9_007_199_254_740_992.0,
        };
        let valor = if self.tipo == Some('f') { f64::from(valor as f32) } else { valor };
        (valor.abs() <= tope).then_some(Numero { valor, tipo: self.tipo })
    }
}

impl std::fmt::Display for Numero {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.tipo {
            Some('f') => write!(f, "{:?}f", self.valor as f32),
            Some('d') => write!(f, "{:?}d", self.valor),
            Some(t) => write!(f, "{}{t}", self.valor),
            None => write!(f, "{}", self.valor),
        }
    }
}

/// Los números de unos datos escritos como los enseña `/data`, con su camino (`a.b`). Lo que
/// va en listas (los objetos de un cofre) no sale: no se puede nombrar en un adaptador.
pub fn numeros_de(t: &str) -> BTreeMap<String, Numero> {
    let mut sale = BTreeMap::new();
    let letras: Vec<char> = t.chars().collect();
    grupo(&letras, 0, "", &mut sale);
    for posicion in ["x", "y", "z"] {
        sale.remove(posicion);
    }
    sale
}

/// Lee `{a: 1, b: {…}}` desde su llave; devuelve dónde sigue.
fn grupo(t: &[char], mut i: usize, antes: &str, sale: &mut BTreeMap<String, Numero>) -> usize {
    if t.get(i) != Some(&'{') {
        return i;
    }
    i += 1;
    loop {
        while t.get(i).is_some_and(|c| *c == ',' || c.is_whitespace()) {
            i += 1;
        }
        if t.get(i).is_none_or(|c| *c == '}') {
            return i + 1;
        }
        let (nombre, sigue) = palabra(t, i, |c| c == ':');
        i = sigue + 1;
        while t.get(i).is_some_and(|c| c.is_whitespace()) {
            i += 1;
        }
        // Un punto en el nombre no se distinguiría de «dentro de».
        let vale = !nombre.contains('.');
        let camino = if antes.is_empty() { nombre } else { format!("{antes}.{nombre}") };
        match t.get(i) {
            Some('{') if vale => i = grupo(t, i, &camino, sale),
            Some('{' | '[') => i = saltar(t, i),
            _ => {
                let texto = t.get(i).is_some_and(|c| COMILLAS.contains(c));
                let (valor, sigue) = palabra(t, i, |c| c == ',' || c == '}');
                if let Some(n) = Numero::leer(&valor).filter(|_| vale && !texto) {
                    sale.insert(camino, n);
                }
                i = sigue;
            }
        }
    }
}

const COMILLAS: [char; 2] = ['\u{22}', '\u{27}'];

/// Una palabra, con o sin comillas, hasta donde diga `fin`.
fn palabra(t: &[char], mut i: usize, fin: impl Fn(char) -> bool) -> (String, usize) {
    let mut sale = String::new();
    let mut comilla = None;
    while let Some(c) = t.get(i).copied() {
        match comilla {
            Some(_) if c == '\\' => {
                i += 1;
                sale.extend(t.get(i));
            }
            Some(q) if c == q => comilla = None,
            Some(_) => sale.push(c),
            None if COMILLAS.contains(&c) => comilla = Some(c),
            None if fin(c) => break,
            None => sale.push(c),
        }
        i += 1;
    }
    (sale.trim().to_owned(), i)
}

/// Pasa por encima de una lista o un grupo enteros.
fn saltar(t: &[char], mut i: usize) -> usize {
    let mut hondo = 0;
    while let Some(c) = t.get(i).copied() {
        match c {
            _ if COMILLAS.contains(&c) => {
                i += 1;
                while let Some(d) = t.get(i).copied().filter(|d| *d != c) {
                    i += if d == '\\' { 2 } else { 1 };
                }
            }
            '{' | '[' => hondo += 1,
            '}' | ']' => hondo -= 1,
            _ => {}
        }
        i += 1;
        if hondo == 0 {
            break;
        }
    }
    i
}

// ---- Los adaptadores del usuario ----

pub fn nombre_mio(t: &str) -> Result<String, String> {
    let n = t.trim().to_lowercase();
    let n = n.strip_prefix("mio:").unwrap_or(&n);
    if n.is_empty() || !n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
        return Err(format!("«{n}» no vale como nombre: usa letras sin acento, números y _"));
    }
    Ok(format!("mio:{n}"))
}

/// `dato nombre [máximo]`, como en `/puente adapta Water agua 1000`.
pub fn leer_adapta(orden: &str) -> Result<(String, String, Option<i64>), String> {
    let partes: Vec<&str> = orden.split_whitespace().collect();
    let (dato, nombre, max) = match partes[..] {
        [d, n] => (d, n, None),
        [d, n, m] => (d, n, Some(m.parse::<i64>().ok().filter(|m| (1..=TOPE).contains(m)).ok_or_else(|| format!("«{m}» no vale como máximo"))?)),
        _ => return Err("Uso: /puente adapta <dato> <nombre> <máximo>".to_owned()),
    };
    Ok((dato.to_owned(), nombre_mio(nombre)?, max))
}

/// `{"mio:calor": {adaptador}, …}`. Uno que no se entiende no se pisa.
pub fn adaptadores_del_usuario(t: Option<&str>) -> Result<Map<String, Value>, String> {
    match t.map(serde_json::from_str::<Value>) {
        None => Ok(Map::new()),
        Some(Ok(Value::Object(o))) => Ok(o),
        Some(Ok(_)) => Err("puente-adaptadores.json está mal; no lo toco".to_owned()),
        Some(Err(e)) => Err(format!("puente-adaptadores.json está mal ({e}); no lo toco")),
    }
}

pub fn con_adaptador(t: Option<&str>, nombre: &str, titulo: Option<&str>, de: &Origen, dato: &str, max: Option<i64>) -> Result<String, String> {
    let mut todos = adaptadores_del_usuario(t)?;
    if todos.contains_key(nombre) {
        return Err(format!("ya tienes un {nombre}: elige otro nombre, o quítalo con /puente desadapta"));
    }
    let titulo = titulo.map_or_else(|| con_mayuscula(&nombre.trim_start_matches("mio:").replace('_', " ")), str::to_owned);
    let mut v = json!({"nombre": titulo, "dato": dato});
    match de {
        Origen::Bloques(b) => v["bloques"] = json!(b),
        Origen::Jugador => v["de"] = json!("jugador"),
        Origen::Marcador => v["de"] = json!("marcador"),
    }
    if let Some(m) = max {
        v["max"] = json!(m);
    }
    leer_adaptador(&v.to_string())?;
    todos.insert(nombre.to_owned(), v);
    serde_json::to_string_pretty(&todos).map_err(|e| e.to_string())
}

fn con_mayuscula(t: &str) -> String {
    t.chars().take(1).flat_map(char::to_uppercase).chain(t.chars().skip(1)).collect()
}

/// Lo más largo que se ve bien en un botón.
const TITULO: usize = 24;

/// «Maná» → `mio:mana` y, si ya está cogido, `mio:mana_2` con el título «Maná 2».
pub fn nombre_libre(t: Option<&str>, titulo: &str) -> Result<(String, String), String> {
    let todos = adaptadores_del_usuario(t)?;
    let titulo: String = titulo.chars().filter(|c| !c.is_control()).take(TITULO).collect();
    let sin_acento = |c: char| match c {
        'á' => 'a',
        'é' => 'e',
        'í' => 'i',
        'ó' => 'o',
        'ú' | 'ü' => 'u',
        'ñ' => 'n',
        c => c,
    };
    let id: String = titulo.to_lowercase().chars().map(sin_acento).map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let id = match id.trim_matches('_') {
        "" => "dato",
        id => id,
    };
    let con = |n: usize| if n == 1 { (format!("mio:{id}"), titulo.trim().to_owned()) } else { (format!("mio:{id}_{n}"), format!("{} {n}", titulo.trim())) };
    (1..1000).map(con).find(|(nombre, _)| !todos.contains_key(nombre)).ok_or_else(|| format!("ya tienes un {id}"))
}

/// Un nombre que se lee, sacado del dato: `x.manaPoints` → «Mana points».
pub fn titulo_del_dato(dato: &str) -> String {
    let ultimo = dato.rsplit(['.', ':', '/']).find(|p| !p.is_empty()).unwrap_or(dato);
    let mut sale = String::new();
    let mut antes_minuscula = false;
    for c in ultimo.chars() {
        if !c.is_alphanumeric() {
            sale.push(' ');
        } else {
            if c.is_uppercase() && antes_minuscula {
                sale.push(' ');
            }
            sale.extend(c.to_lowercase());
        }
        antes_minuscula = c.is_lowercase() || c.is_ascii_digit();
    }
    con_mayuscula(&sale.split_whitespace().collect::<Vec<_>>().join(" ")).chars().take(TITULO).collect()
}

/// El tope de un dato, si el mod guarda otro al lado que lo dice (`Mana` y `MaxMana`).
pub fn maximo_del_dato(dato: &str, numeros: &BTreeMap<String, Numero>) -> Option<i64> {
    let partes = |d: &str| d.rsplit_once('.').map_or_else(|| (String::new(), d.to_lowercase()), |(a, b)| (a.to_owned(), b.to_lowercase()));
    let es_tope = |n: &str| ["max", "cap", "tope", "limit"].iter().any(|x| n.contains(x));
    let (grupo, nombre) = partes(dato);
    let hay = numeros.get(dato)?.valor;
    if es_tope(&nombre) {
        return None;
    }
    let topes: Vec<(String, i64)> = numeros
        .iter()
        .map(|(d, n)| (partes(d), n.valor))
        .filter(|((g, n), v)| *g == grupo && es_tope(n) && *v >= hay && (1.0..=TOPE as f64).contains(v))
        .map(|((_, n), v)| (n, v as i64))
        .collect();
    let suyo = topes.iter().find(|(n, _)| n.contains(&nombre));
    suyo.or(if topes.len() == 1 { topes.first() } else { None }).map(|(_, v)| *v)
}

pub fn sin_adaptador(t: Option<&str>, nombre: &str) -> Result<String, String> {
    let mut todos = adaptadores_del_usuario(t)?;
    todos.remove(nombre).ok_or_else(|| format!("no tienes ningún {nombre}"))?;
    serde_json::to_string_pretty(&todos).map_err(|e| e.to_string())
}

/// Si algo se quedó con lo que se le puso, visto uno y dos turnos después. Lo que cambie
/// él solo cada turno (`ahora - visto`) no cuenta.
pub fn hizo_caso(antes: f64, puesto: f64, visto: f64, ahora: f64) -> bool {
    let sin_lo_suyo = visto - (ahora - visto);
    antes == puesto || (sin_lo_suyo - puesto).abs() < (sin_lo_suyo - antes).abs()
}

/// `{"nombre": "Calor", "bloques": ["mod:horno"], "dato": "Calor", "max": 200}`, o con
/// `"de": "jugador"` o `"de": "marcador"` en lugar de los bloques.
pub fn leer_adaptador(t: &str) -> Result<Cantidad, String> {
    let v: Value = serde_json::from_str(t).map_err(|e| e.to_string())?;
    let entero = |campo: &str| match v.get(campo) {
        None => Ok(None),
        Some(n) => n.as_i64().filter(|n| (0..=TOPE).contains(n)).map(Some).ok_or_else(|| format!("«{campo}» debe ser un número entero, 0 o más")),
    };
    let de = match v.get("de").map(|d| d.as_str().unwrap_or_default()) {
        Some("jugador") => Origen::Jugador,
        Some("marcador") => Origen::Marcador,
        Some(_) => return Err("«de» solo puede ser «jugador» o «marcador»".to_owned()),
        None => {
            let bloques: Vec<String> = v["bloques"].as_array().into_iter().flatten().filter_map(|b| b.as_str().map(str::to_owned)).collect();
            if bloques.is_empty() || bloques.iter().any(|b| !b.contains(':')) {
                return Err("«bloques» debe ser una lista de ids".to_owned());
            }
            Origen::Bloques(bloques)
        }
    };
    let dato = texto(&v, "dato")?;
    // Un marcador se llama como quiera, también con puntos.
    let dato: Vec<String> = if de == Origen::Marcador { vec![dato] } else { dato.split('.').map(str::to_owned).collect() };
    if dato.iter().any(|n| n.is_empty() || n.contains(['"', '\\']) || n.chars().any(char::is_control)) {
        return Err("«dato» tiene un nombre que no vale".to_owned());
    }
    let donde = if matches!(de, Origen::Bloques(_)) { Donde::Lugar } else { Donde::Jugador };
    let adaptador = Adaptador { de, dato, max: entero("max")?, si_falta: entero("si_falta")? };
    Ok(Cantidad { titulo: texto(&v, "nombre")?, recurso: true, donde, servicio: String::new(), adaptador: Some(adaptador) })
}

fn texto(v: &Value, campo: &str) -> Result<String, String> {
    v.get(campo).and_then(Value::as_str).filter(|t| !t.is_empty()).map(str::to_owned).ok_or_else(|| format!("falta «{campo}»"))
}

/// Una entrada de `puente:recurso`, `puente:valor_jugador` o `puente:estado_lugar`.
pub fn leer_cantidad(forma: &str, v: &Value) -> Result<Cantidad, String> {
    let donde = match (forma, v.get("donde").and_then(Value::as_str)) {
        (VALOR_JUGADOR, None | Some("jugador")) | (RECURSO, Some("jugador")) => Donde::Jugador,
        (ESTADO_LUGAR, None | Some("lugar")) | (RECURSO, None | Some("bloque")) => Donde::Lugar,
        (_, Some(otro)) => return Err(format!("«donde» no puede ser «{otro}»")),
        _ => return Err(format!("{forma} no es una cantidad")),
    };
    Ok(Cantidad { titulo: texto(v, "nombre")?, recurso: forma == RECURSO, donde, servicio: texto(v, "servicio")?, adaptador: None })
}

/// La respuesta a `leer`: cuánto hay y el máximo, si lo dice. `null`: ahí no hay de eso.
pub fn leer_respuesta(v: &Value) -> Result<Option<(i64, Option<i64>)>, String> {
    match v.get("cantidad") {
        Some(Value::Null) => Ok(None),
        Some(n) if n.is_i64() => Ok(n.as_i64().map(|n| (n, v.get("max").and_then(Value::as_i64)))),
        _ => Err("la respuesta no dice «cantidad»".to_owned()),
    }
}

/// La respuesta a `sumar`: lo que de verdad cambió. Nunca más de lo pedido ni al revés.
pub fn leer_sumado(v: &Value, pedido: i64) -> Result<i64, String> {
    let hecho = v.get("sumado").and_then(Value::as_i64).ok_or("la respuesta no dice «sumado»")?;
    if hecho != 0 && (hecho.signum() != pedido.signum() || hecho.unsigned_abs() > pedido.unsigned_abs()) {
        return Err(format!("se pidió sumar {pedido} y dice que sumó {hecho}"));
    }
    Ok(hecho)
}

// ---- Reglas ----

#[derive(Clone, Debug, PartialEq)]
pub enum Cuanto {
    Fijo(i64),
    /// Un número que trae el suceso.
    Campo { campo: String, por: f64 },
    /// El valor de un objeto que trae el suceso.
    Valor { valor: String, de: String, por: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Condicion {
    Texto { campo: String, patrones: Vec<String> },
    Numero { campo: String, min: Option<f64>, max: Option<f64> },
    /// Una cantidad de otro mod, leída en ese momento.
    Entre { que: String, min: Option<i64>, max: Option<i64> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cuando {
    Suceso(String),
    CadaSegundos(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Efecto {
    pub id: String,
    pub segundos: i32,
    pub nivel: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reaccion {
    pub cuando: Cuando,
    pub si: Vec<Condicion>,
    pub paga: Vec<(String, Cuanto)>,
    pub suma: Vec<(String, Cuanto)>,
    pub efectos: Vec<Efecto>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Conversion {
    pub de: String,
    pub a: String,
    /// Tantas de `de` por tantas de `a`; nunca se parte un lote.
    pub da: (i64, i64),
    pub lotes_por_segundo: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Regla {
    Reaccion(Reaccion),
    Conversion(Conversion),
}

/// `id:nombre` sin partes vacías ni espacios.
fn nombre(t: &str) -> Result<String, String> {
    let bien = t.split_once(':').is_some_and(|(a, b)| !a.is_empty() && !b.is_empty()) && !t.contains(char::is_whitespace);
    if bien { Ok(t.to_owned()) } else { Err(format!("«{t}» no tiene la forma mod:nombre")) }
}

fn objeto<'a>(v: &'a Value, que: &str) -> Result<&'a Map<String, Value>, String> {
    let o = v.as_object().ok_or_else(|| format!("{que} no es un objeto {{…}}"))?;
    if o.len() > PARTES { Err(format!("{que} tiene más de {PARTES} cosas")) } else { Ok(o) }
}

/// Un nombre mal escrito no se calla: se dice cuál es.
fn solo(o: &Map<String, Value>, validos: &[&str], que: &str) -> Result<(), String> {
    match o.keys().find(|k| !validos.contains(&k.as_str())) {
        Some(k) => Err(format!("{que} no conoce «{k}»; valen: {}", validos.join(", "))),
        None => Ok(()),
    }
}

fn entero(v: &Value, que: &str, min: i64, max: i64) -> Result<i64, String> {
    v.as_i64().filter(|n| (min..=max).contains(n)).ok_or_else(|| format!("{que} debe ser un entero entre {min} y {max}"))
}

fn cuanto(v: &Value) -> Result<Cuanto, String> {
    if v.is_number() {
        return match entero(v, "la cantidad", -TOPE, TOPE)? {
            0 => Err("la cantidad no puede ser 0".to_owned()),
            n => Ok(Cuanto::Fijo(n)),
        };
    }
    let o = objeto(v, "la cantidad")?;
    let por = match o.get("por") {
        None => 1.0,
        Some(p) => p.as_f64().filter(|p| *p != 0.0 && p.abs() <= TOPE as f64).ok_or("«por» debe ser un número distinto de 0")?,
    };
    if o.contains_key("valor") {
        solo(o, &["valor", "de", "por"], "la cantidad")?;
        return Ok(Cuanto::Valor { valor: nombre(&texto(v, "valor")?)?, de: texto(v, "de")?, por });
    }
    solo(o, &["campo", "por"], "la cantidad")?;
    Ok(Cuanto::Campo { campo: texto(v, "campo")?, por })
}

fn cantidades(v: Option<&Value>, que: &str) -> Result<Vec<(String, Cuanto)>, String> {
    let Some(v) = v else { return Ok(Vec::new()) };
    objeto(v, que)?.iter().map(|(k, x)| Ok((nombre(k)?, cuanto(x)?))).collect()
}

fn condiciones(v: &Value) -> Result<Vec<Condicion>, String> {
    let mut salida = Vec::new();
    for (campo, x) in v.get("si").map(|s| objeto(s, "«si»")).transpose()?.into_iter().flatten() {
        let campo = campo.clone();
        salida.push(match x {
            Value::String(t) => Condicion::Texto { campo, patrones: vec![t.clone()] },
            Value::Array(a) => {
                let patrones: Option<Vec<String>> = a.iter().map(|t| t.as_str().map(str::to_owned)).collect();
                Condicion::Texto { patrones: patrones.filter(|p| !p.is_empty()).ok_or_else(|| format!("«si.{campo}» no es una lista de textos"))?, campo }
            }
            Value::Object(o) => {
                solo(o, &["min", "max"], "«si»")?;
                if o.values().any(|n| !n.is_number()) {
                    return Err(format!("«si.{campo}»: min y max deben ser números"));
                }
                let (min, max) = (o.get("min").and_then(Value::as_f64), o.get("max").and_then(Value::as_f64));
                if min.is_none() && max.is_none() {
                    return Err(format!("«si.{campo}» necesita min o max"));
                }
                Condicion::Numero { campo, min, max }
            }
            _ => return Err(format!("«si.{campo}» debe ser un texto, una lista o min/max")),
        });
    }
    for (que, x) in v.get("entre").map(|s| objeto(s, "«entre»")).transpose()?.into_iter().flatten() {
        let mal = || format!("«entre.{que}» debe ser [mínimo, máximo]; uno puede ser null");
        let Some([a, b]) = x.as_array().map(Vec::as_slice) else { return Err(mal()) };
        if [a, b].iter().any(|n| !n.is_null() && !n.is_i64()) || (a.is_null() && b.is_null()) {
            return Err(mal());
        }
        salida.push(Condicion::Entre { que: nombre(que)?, min: a.as_i64(), max: b.as_i64() });
    }
    Ok(salida)
}

fn efectos(v: Option<&Value>) -> Result<Vec<Efecto>, String> {
    let Some(v) = v else { return Ok(Vec::new()) };
    objeto(v, "«efectos»")?
        .iter()
        .map(|(id, x)| {
            solo(objeto(x, "el efecto")?, &["segundos", "nivel"], "el efecto")?;
            Ok(Efecto {
                id: nombre(id)?,
                segundos: entero(&x["segundos"], "«segundos»", 1, 3600)? as i32,
                nivel: x.get("nivel").map_or(Ok(1), |n| entero(n, "«nivel»", 1, 10))? as i32,
            })
        })
        .collect()
}

/// En las reglas de cada tantos segundos: «si» o «no».
pub const AGACHADO: &str = "agachado";

/// Una regla escrita en un archivo.
pub fn leer_regla(v: &Value) -> Result<Regla, String> {
    let o = objeto(v, "la regla")?;
    if o.contains_key("convierte") {
        solo(o, &["nota", "convierte", "en", "da", "lotes_por_segundo"], "la conversión")?;
        let (de, a) = (nombre(&texto(v, "convierte")?)?, nombre(&texto(v, "en")?)?);
        if de == a {
            return Err("no se convierte algo en lo mismo".to_owned());
        }
        let Some([x, y]) = v["da"].as_array().map(Vec::as_slice) else {
            return Err("«da» debe ser [cuánto gasta, cuánto da]".to_owned());
        };
        let da = (entero(x, "«da»", 1, 1_000_000)?, entero(y, "«da»", 1, 1_000_000)?);
        let lotes_por_segundo = v.get("lotes_por_segundo").map_or(Ok(20), |n| entero(n, "«lotes_por_segundo»", 1, 1_000_000))?;
        return Ok(Regla::Conversion(Conversion { de, a, da, lotes_por_segundo }));
    }
    solo(o, &["nota", "al_ocurrir", "cada_segundos", "si", "entre", "paga", "suma", "efectos"], "la regla")?;
    let cuando = match (o.get("al_ocurrir"), o.get("cada_segundos")) {
        (Some(_), None) => Cuando::Suceso(nombre(&texto(v, "al_ocurrir")?)?),
        (None, Some(n)) => Cuando::CadaSegundos(entero(n, "«cada_segundos»", 1, 3600)? as u32),
        _ => return Err("la regla debe llevar «al_ocurrir», «cada_segundos» o «convierte» (solo uno)".to_owned()),
    };
    let regla = Reaccion {
        cuando,
        si: condiciones(v)?,
        paga: cantidades(o.get("paga"), "«paga»")?,
        suma: cantidades(o.get("suma"), "«suma»")?,
        efectos: efectos(o.get("efectos"))?,
    };
    if regla.paga.iter().any(|(_, c)| matches!(c, Cuanto::Fijo(n) if *n < 0)) {
        return Err("«paga» no puede ser negativo".to_owned());
    }
    if regla.suma.is_empty() && regla.efectos.is_empty() && regla.paga.is_empty() {
        return Err("la regla no hace nada: le falta «suma», «paga» o «efectos»".to_owned());
    }
    Ok(Regla::Reaccion(regla))
}

/// Un archivo: una regla, una lista, o `{"reglas":[…],"apagar":[…]}`.
/// Devuelve cada regla con su puesto y los nombres apagados.
pub fn leer_archivo(texto: &str) -> Result<(Vec<Result<Regla, String>>, Vec<String>), String> {
    let v: Value = serde_json::from_str(texto).map_err(|e| format!("no es JSON: línea {}", e.line()))?;
    let (reglas, apagar) = match &v {
        Value::Array(a) => (a.clone(), Vec::new()),
        Value::Object(o) if o.contains_key("reglas") || o.contains_key("apagar") => {
            solo(o, &["nota", "reglas", "apagar"], "el archivo")?;
            let lista = |campo: &str| match o.get(campo) {
                None => Ok(Vec::new()),
                Some(Value::Array(a)) => Ok(a.clone()),
                Some(_) => Err(format!("«{campo}» no es una lista")),
            };
            let apagar: Option<Vec<String>> = lista("apagar")?.iter().map(|x| x.as_str().map(str::to_owned)).collect();
            (lista("reglas")?, apagar.ok_or("«apagar» solo lleva textos")?)
        }
        Value::Object(_) => (vec![v.clone()], Vec::new()),
        _ => return Err("no es una regla ni una lista de reglas".to_owned()),
    };
    Ok((reglas.iter().map(leer_regla).collect(), apagar))
}

impl Cuanto {
    /// La cuenta. `arriba`: lo que se paga se redondea a favor del que cobra.
    pub fn calcular(&self, suceso: &Value, valor_de: &dyn Fn(&str, &str) -> Option<i64>, arriba: bool) -> Option<i64> {
        let (n, por) = match self {
            Cuanto::Fijo(n) => return Some(*n),
            Cuanto::Campo { campo, por } => (suceso.get(campo)?.as_f64()?, *por),
            Cuanto::Valor { valor, de, por } => (valor_de(valor, suceso.get(de)?.as_str()?)? as f64, *por),
        };
        let x = n * por;
        let x = if arriba { (x - 1e-9).ceil() } else { x.signum() * (x.abs() + 1e-9).floor() };
        x.is_finite().then(|| x.clamp(-(TOPE as f64), TOPE as f64) as i64)
    }

    fn explicar(&self, en: bool, signo: bool, nombre: &Nombrar) -> String {
        match self {
            Cuanto::Fijo(n) if signo && *n > 0 => format!("+{n}"),
            Cuanto::Fijo(n) => n.to_string(),
            Cuanto::Campo { campo, por } if *por == 1.0 => format!("«{campo}»"),
            Cuanto::Campo { campo, por } => segun!(en, "{por} por «{campo}»", "{por} times «{campo}»"),
            Cuanto::Valor { valor, de, por } if *por == 1.0 => {
                let valor = nombre("", valor);
                segun!(en, "lo que vale «{de}» en {valor}", "what «{de}» is worth in {valor}")
            }
            Cuanto::Valor { valor, de, por } => {
                let valor = nombre("", valor);
                segun!(en, "{por} por lo que vale «{de}» en {valor}", "{por} times what «{de}» is worth in {valor}")
            }
        }
    }
}

/// `*` al final vale por cualquier cosa.
fn encaja(patron: &str, texto: &str) -> bool {
    patron.strip_suffix('*').map_or(patron == texto, |p| texto.starts_with(p))
}

fn dentro<T: PartialOrd + Copy>(n: T, min: Option<T>, max: Option<T>) -> bool {
    min.is_none_or(|m| n >= m) && max.is_none_or(|m| n <= m)
}

type Nombrar<'a> = dyn Fn(&str, &str) -> String + 'a;

impl Condicion {
    /// Lo que se sabe solo con el suceso. `Entre` se mira aparte.
    pub fn cumple(&self, suceso: &Value) -> bool {
        match self {
            Condicion::Texto { campo, patrones } => {
                suceso.get(campo).and_then(Value::as_str).is_some_and(|t| patrones.iter().any(|p| encaja(p, t)))
            }
            Condicion::Numero { campo, min, max } => suceso.get(campo).and_then(Value::as_f64).is_some_and(|n| dentro(n, *min, *max)),
            Condicion::Entre { .. } => true,
        }
    }

    pub fn entre(n: i64, min: Option<i64>, max: Option<i64>) -> bool {
        dentro(n, min, max)
    }

    fn explicar(&self, en: bool, nombre: &Nombrar) -> String {
        let rango = |min: Option<String>, max: Option<String>| match (min, max) {
            (Some(a), Some(b)) => segun!(en, "está entre {a} y {b}", "is between {a} and {b}"),
            (Some(a), None) => segun!(en, "es {a} o más", "is {a} or more"),
            (None, Some(b)) => segun!(en, "es {b} o menos", "is {b} or less"),
            _ => String::new(),
        };
        match self {
            Condicion::Texto { campo, patrones } if campo == AGACHADO && patrones.as_slice() == ["si"] => {
                segun!(en, "estás agachado", "you are sneaking")
            }
            Condicion::Texto { campo, patrones } => {
                let cuales = patrones.iter().map(|p| nombre(campo, p)).collect::<Vec<_>>().join(if en { " or " } else { " o " });
                segun!(en, "«{campo}» es {cuales}", "«{campo}» is {cuales}")
            }
            Condicion::Numero { campo, min, max } => format!("«{campo}» {}", rango(min.map(|n| n.to_string()), max.map(|n| n.to_string()))),
            Condicion::Entre { que, min, max } => format!("{} {}", nombre("", que), rango(min.map(|n| n.to_string()), max.map(|n| n.to_string()))),
        }
    }
}

impl Conversion {
    /// Para reconocerla aunque cambie de sitio en su archivo.
    pub fn clave(&self) -> String {
        format!("{}>{} {}:{}", self.de, self.a, self.da.0, self.da.1)
    }

    /// Cuántos lotes enteros pasan con lo que hay y lo que cabe.
    pub fn lotes(&self, hay: i64, cabe: i64, tope: i64) -> i64 {
        (hay / self.da.0).min(cabe / self.da.1).min(tope).min(TOPE / self.da.0.max(self.da.1)).max(0)
    }
}

impl Regla {
    pub fn conversion(&self) -> Option<&Conversion> {
        if let Regla::Conversion(c) = self { Some(c) } else { None }
    }

    /// La regla dicha con palabras.
    pub fn explicar(&self, en: bool) -> String {
        self.explicar_con(en, &|_, id| id.to_owned())
    }

    /// Lo mismo, llamando a cada cosa como diga `nombre`, que recibe su clase (vacía en cantidades
    /// y sucesos; `efecto`, o el campo del suceso) y su id.
    pub fn explicar_con(&self, en: bool, nombre: &Nombrar) -> String {
        match self {
            Regla::Conversion(c) => {
                let ((gasta, da), de, a) = (c.da, nombre("", &c.de), nombre("", &c.a));
                segun!(en, "El conversor cambia {gasta} de {de} por {da} de {a}", "The converter turns {gasta} of {de} into {da} of {a}")
            }
            Regla::Reaccion(r) => {
                let mut t = match &r.cuando {
                    Cuando::Suceso(s) => {
                        let s = nombre("", s);
                        segun!(en, "Al ocurrir {s}", "On {s}")
                    }
                    Cuando::CadaSegundos(1) => segun!(en, "Cada segundo", "Every second"),
                    Cuando::CadaSegundos(n) => segun!(en, "Cada {n} segundos", "Every {n} seconds"),
                };
                if !r.si.is_empty() {
                    let si = r.si.iter().map(|c| c.explicar(en, nombre)).collect::<Vec<_>>().join(if en { " and " } else { " y " });
                    t += &segun!(en, ", si {si}", ", if {si}");
                }
                let mut hace: Vec<String> = r.paga.iter().map(|(q, c)| {
                    let (n, q) = (c.explicar(en, false, nombre), nombre("", q));
                    segun!(en, "gasta {n} de {q}", "spends {n} of {q}")
                }).collect();
                hace.extend(r.suma.iter().map(|(q, c)| format!("{} {}", nombre("", q), c.explicar(en, true, nombre))));
                hace.extend(r.efectos.iter().map(|e| {
                    let (id, s) = (nombre("efecto", &e.id), e.segundos);
                    segun!(en, "da {id} {s} s", "gives {id} {s} s")
                }));
                format!("{t}: {}", hace.join(", "))
            }
        }
    }

    /// Los objetos y líquidos que se pueden señalar: lo que entra y lo que sale, como
    /// (`item` o `fluido`, id, cuánto).
    pub fn cosas(&self) -> [Vec<(&'static str, &str, i64)>; 2] {
        fn cosa(que: &str, n: i64) -> Option<(&'static str, &str, i64)> {
            match que.split_once(':')? {
                ("fluido", id) => Some(("fluido", id, n)),
                ("objeto", id) => Some(("item", id, n)),
                _ => None,
            }
        }
        match self {
            Regla::Conversion(c) => [cosa(&c.de, c.da.0).into_iter().collect(), cosa(&c.a, c.da.1).into_iter().collect()],
            Regla::Reaccion(r) => {
                let (mut entra, mut sale) = (Vec::new(), Vec::new());
                for c in &r.si {
                    if let Condicion::Texto { campo, patrones } = c
                        && matches!(campo.as_str(), "objeto" | "bloque")
                    {
                        entra.extend(patrones.iter().filter(|p| !p.contains('*')).map(|p| ("item", p.as_str(), 1)));
                    }
                }
                let fijo = |c: &Cuanto| if let Cuanto::Fijo(n) = c { *n } else { 1 };
                entra.extend(r.paga.iter().filter_map(|(q, c)| cosa(q, fijo(c))));
                for (q, c) in &r.suma {
                    let n = fijo(c);
                    if let Some(x) = cosa(q, n.abs()) {
                        if n < 0 { entra.push(x) } else { sale.push(x) }
                    }
                }
                [entra, sale]
            }
        }
    }

    /// Las cantidades que toca, los sucesos y los valores de objeto que necesita.
    pub fn necesita(&self) -> (BTreeSet<&str>, Option<&str>, BTreeSet<&str>) {
        match self {
            Regla::Conversion(c) => ([c.de.as_str(), c.a.as_str()].into(), None, BTreeSet::new()),
            Regla::Reaccion(r) => {
                let todas = || r.paga.iter().chain(&r.suma);
                let mut cantidades: BTreeSet<&str> = todas().map(|(q, _)| q.as_str()).collect();
                cantidades.extend(r.si.iter().filter_map(|c| match c {
                    Condicion::Entre { que, .. } => Some(que.as_str()),
                    _ => None,
                }));
                let valores = todas().filter_map(|(_, c)| if let Cuanto::Valor { valor, .. } = c { Some(valor.as_str()) } else { None });
                let suceso = if let Cuando::Suceso(s) = &r.cuando { Some(s.as_str()) } else { None };
                (cantidades, suceso, valores.collect())
            }
        }
    }

    /// Los cambios fijos de una cosa por otra: (de, a, cuánto da cada unidad).
    pub fn cambios(&self) -> Vec<(&str, &str, f64)> {
        match self {
            Regla::Conversion(c) => vec![(&c.de, &c.a, c.da.1 as f64 / c.da.0 as f64)],
            Regla::Reaccion(r) => match r.paga.as_slice() {
                [(de, Cuanto::Fijo(p))] => r
                    .suma
                    .iter()
                    .filter_map(|(a, c)| match c {
                        Cuanto::Fijo(n) if *n > 0 => Some((de.as_str(), a.as_str(), *n as f64 / *p as f64)),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            },
        }
    }
}

/// Cómo se llama el archivo de reglas del usuario.
pub const DEL_USUARIO: &str = "puente-reglas.json";

/// Así empieza el motivo de una regla que daría recursos gratis.
pub const VUELTA: &str = "con las otras reglas";

/// Lo aceptado hasta ahora; rechaza la regla que cerraría una vuelta que gana recursos.
#[derive(Default)]
pub struct Vueltas(Vec<(String, String, f64)>);

impl Vueltas {
    /// Lo más que sale de una unidad de `de` convertida, por el camino que sea, en `a`.
    fn mejor(&self, de: &str, a: &str) -> Option<f64> {
        let mut hay: BTreeMap<&str, f64> = [(de, 1.0)].into();
        // Sin vueltas que ganen, el mejor camino no repite: basta un paso por cambio.
        for _ in 0..self.0.len() {
            let mut igual = true;
            for (x, y, r) in &self.0 {
                let Some(n) = hay.get(x.as_str()).map(|n| n * r) else { continue };
                let antes = hay.entry(y).or_insert(0.0);
                if n > *antes * (1.0 + 1e-9) {
                    *antes = n;
                    igual = false;
                }
            }
            if igual {
                break;
            }
        }
        hay.get(a).copied()
    }

    /// Si ese cambio cerraría una vuelta que gana.
    pub fn gana(&self, de: &str, a: &str, razon: f64) -> bool {
        self.mejor(a, de).is_some_and(|vuelta| vuelta * razon > 1.0 + 1e-9)
    }

    pub fn admitir(&mut self, regla: &Regla) -> Result<(), String> {
        let antes = self.0.len();
        for (de, a, r) in regla.cambios() {
            if self.gana(de, a, r) {
                self.0.truncate(antes);
                return Err(format!("con las otras reglas, ir de {de} a {a} y volver daría recursos gratis"));
            }
            self.0.push((de.to_owned(), a.to_owned(), r));
        }
        Ok(())
    }
}

/// Si una regla nueva cabe con las que ya funcionan, sean de quien sean: ni repetida ni con vuelta.
pub fn cabe_con<'a>(otras: impl IntoIterator<Item = &'a Regla>, nueva: &Regla) -> Result<(), String> {
    let mut vueltas = Vueltas::default();
    for r in otras {
        if let (Some(a), Some(b)) = (r.conversion(), nueva.conversion())
            && (&a.de, &a.a) == (&b.de, &b.a)
        {
            return Err("ya hay una conversión de eso en eso".to_owned());
        }
        let _ = vueltas.admitir(r);
    }
    vueltas.admitir(nueva)
}

// ---- Valores de objeto ----

/// Una receta para calcular: cada hueco con sus opciones y cuántas veces, y lo que sale.
#[derive(Clone, Debug)]
pub struct Receta {
    pub entradas: Vec<(BTreeSet<String>, i64)>,
    pub salida: String,
    pub cantidad: i64,
}

/// Lo que una receta deja en la mano de un ingrediente (el cubo de la leche).
pub fn resto(id: &str) -> Option<&'static str> {
    match id {
        "minecraft:honey_bottle" | "minecraft:dragon_breath" => Some("minecraft:glass_bottle"),
        _ if id.ends_with("_bucket") => Some("minecraft:bucket"),
        _ => None,
    }
}

/// Completa la tabla con las recetas: lo fabricado vale lo que cuestan sus ingredientes por
/// el camino más barato, así fabricar nunca gana. Lo que puso el mod no se toca.
///
/// Los `crudos` (menas, metales en bruto) no se fabrican: valen lo que sale de ellos, y si salen
/// cosas distintas, la que más vale. Así transformarlos tampoco gana.
pub fn completar_valores(tabla: &BTreeMap<String, i64>, recetas: &[Receta], crudos: &BTreeSet<String>) -> BTreeMap<String, i64> {
    let valores = por_ingredientes(tabla, recetas);
    let mut de_crudos: BTreeMap<String, i64> = BTreeMap::new();
    for r in recetas {
        let ([(opciones, n)], Some(sale)) = (r.entradas.as_slice(), valores.get(&r.salida)) else { continue };
        // Solo uno por uno: nueve brutos hacen un bloque, pero eso no dice qué vale el bruto.
        let Some(vale) = sale.checked_mul(r.cantidad).filter(|v| *n == 1 && (1..=TOPE).contains(v)) else { continue };
        for o in opciones.iter().filter(|o| crudos.contains(*o) && !valores.contains_key(*o)) {
            let v = de_crudos.entry(o.clone()).or_insert(vale);
            *v = vale.max(*v);
        }
    }
    if de_crudos.is_empty() {
        return valores;
    }
    // Otra vuelta para lo que se fabrica con ellos, como el bloque de metal en bruto.
    de_crudos.extend(tabla.clone());
    por_ingredientes(&de_crudos, recetas)
}

fn por_ingredientes(tabla: &BTreeMap<String, i64>, recetas: &[Receta]) -> BTreeMap<String, i64> {
    let mut valores = tabla.clone();
    // Cada vuelta solo pone o abarata; con enteros positivos se acaba.
    for _ in 0..200 {
        let mut igual = true;
        for r in recetas {
            if tabla.contains_key(&r.salida) || r.cantidad < 1 {
                continue;
            }
            let hueco = |(opciones, n): &(BTreeSet<String>, i64)| {
                let uno = |o: &String| {
                    let v = *valores.get(o)?;
                    match resto(o) {
                        Some(vacio) => Some((v - valores.get(vacio)?).max(0)),
                        None => Some(v),
                    }
                };
                opciones.iter().filter_map(uno).min()?.checked_mul(*n)
            };
            let suma = r.entradas.iter().map(hueco).try_fold(0i64, |s, x| s.checked_add(x?));
            let Some(vale) = suma.map(|s| s / r.cantidad).filter(|v| (1..=TOPE).contains(v)) else { continue };
            if valores.get(&r.salida).is_none_or(|v| vale < *v) {
                valores.insert(r.salida.clone(), vale);
                igual = false;
            }
        }
        if igual {
            break;
        }
    }
    valores
}

/// La tabla de una entrada de `puente:valor_objeto`.
pub fn leer_tabla(v: &Value) -> Result<(String, BTreeMap<String, i64>, bool), String> {
    let tabla = v.get("tabla").and_then(Value::as_object).ok_or("falta «tabla»")?;
    let tabla = tabla
        .iter()
        .map(|(k, n)| Ok((nombre(k)?, entero(n, k, 1, TOPE)?)))
        .collect::<Result<BTreeMap<_, _>, String>>()?;
    Ok((texto(v, "nombre")?, tabla, v.get("calcular").and_then(Value::as_bool).unwrap_or(false)))
}

// ---- Escribir reglas desde el chat ----

/// `suceso cosa cantidad`, como en `/puente une magia:hechizo clima:temperatura 2`.
pub fn escribir_une(orden: &str) -> Result<Value, String> {
    let [suceso, que, n] = orden.split_whitespace().collect::<Vec<_>>()[..] else {
        return Err("Uso: /puente une <suceso> <cosa> <cantidad>".to_owned());
    };
    let n: i64 = n.parse().map_err(|_| format!("«{n}» no es un número entero"))?;
    let v = json!({"al_ocurrir": suceso, "suma": {que: n}});
    leer_regla(&v).map(|_| v)
}

/// `de a gasta da`, como en `/puente convierte maquinas:presion magia:mana 10 1`.
pub fn escribir_convierte(orden: &str) -> Result<Value, String> {
    let [de, a, x, y] = orden.split_whitespace().collect::<Vec<_>>()[..] else {
        return Err("Uso: /puente convierte <de> <a> <gasta> <da>".to_owned());
    };
    let numero = |t: &str| t.parse::<i64>().map_err(|_| format!("«{t}» no es un número entero"));
    let v = json!({"convierte": de, "en": a, "da": [numero(x)?, numero(y)?]});
    leer_regla(&v).map(|_| v)
}

/// El archivo del usuario con una regla más. Uno que no se entiende no se pisa.
pub fn anadir(archivo: Option<&str>, regla: Value) -> Result<String, String> {
    editar(archivo, |reglas| {
        if reglas.contains(&regla) {
            return Err("esa regla ya está".to_owned());
        }
        reglas.push(regla);
        Ok(())
    })
}

/// El archivo del usuario sin la regla número `n` (desde 1). Lo apagado por número sigue siendo
/// lo mismo aunque las demás cambien de sitio.
pub fn quitar(archivo: Option<&str>, n: usize) -> Result<String, String> {
    let nuevo = quitar_regla(archivo, n)?;
    let mut v: Value = serde_json::from_str(&nuevo).map_err(|e| e.to_string())?;
    let Some(apagar) = v.get_mut("apagar").and_then(Value::as_array_mut) else { return Ok(nuevo) };
    let numero = |x: &Value| x.as_str()?.strip_prefix(DEL_USUARIO)?.strip_prefix('#')?.parse::<usize>().ok();
    apagar.retain(|x| numero(x) != Some(n));
    for x in apagar.iter_mut() {
        if let Some(k) = numero(x).filter(|k| *k > n) {
            *x = json!(format!("{DEL_USUARIO}#{}", k - 1));
        }
    }
    serde_json::to_string_pretty(&v).map_err(|e| e.to_string())
}

fn quitar_regla(archivo: Option<&str>, n: usize) -> Result<String, String> {
    editar(archivo, |reglas| {
        if n == 0 || n > reglas.len() {
            return Err(format!("no hay regla tuya con el número {n}"));
        }
        reglas.remove(n - 1);
        Ok(())
    })
}

/// El archivo del usuario con esa regla (por su nombre) encendida o apagada. `hermanas`: las demás de
/// su mismo archivo, que siguen apagadas si lo estaban por él.
pub fn encender(archivo: Option<&str>, regla: &str, si: bool, hermanas: &[String]) -> Result<String, String> {
    let mut v = abrir(archivo)?;
    let apagar = v.as_object_mut().ok_or("no es un objeto JSON")?.entry("apagar").or_insert_with(|| json!([]));
    let apagar = apagar.as_array_mut().ok_or("«apagar» no es una lista")?;
    // Puede estar apagada por su nombre o por el de su archivo entero.
    let archivo = regla.split_once('#').map_or(regla, |(a, _)| a);
    let todas = apagar.iter().any(|x| x == archivo);
    apagar.retain(|x| x != regla && !(si && x == archivo));
    if si && todas && archivo != regla {
        for h in hermanas.iter().filter(|h| *h != regla) {
            if !apagar.iter().any(|x| x == h.as_str()) {
                apagar.push(json!(h));
            }
        }
    }
    if !si {
        apagar.push(json!(regla));
    }
    serde_json::to_string_pretty(&v).map_err(|e| e.to_string())
}

/// Lo elegido en la pantalla del jugador, hecho regla:
/// `{"cuando": "tiempo" | "agachado" | suceso, "cada": n, "gasta": [cosa, n], "da": [cosa, n], "si": [cosa, menos, n]}`.
/// En «da», `efecto:<id>` es un efecto y su número, los segundos.
pub fn escribir_jugador(e: &Value) -> Result<Value, String> {
    let mut v = json!({});
    match e["cuando"].as_str().unwrap_or("tiempo") {
        "tiempo" => v["cada_segundos"] = e["cada"].clone(),
        AGACHADO => {
            v["cada_segundos"] = e["cada"].clone();
            v["si"] = json!({AGACHADO: "si"});
        }
        suceso => v["al_ocurrir"] = json!(suceso),
    }
    let (gasta, da) = (e["gasta"][0].as_str(), e["da"][0].as_str());
    if gasta.is_some() && gasta == da {
        return Err("no se cambia algo por lo mismo".to_owned());
    }
    // Ni quitar en «da» ni dar en «gasta».
    let cuanto = |lado: &str| entero(&e[lado][1], "la cantidad", 1, TOPE);
    if let Some(q) = gasta {
        v["paga"] = json!({q: cuanto("gasta")?});
    }
    if let Some(q) = da {
        match q.strip_prefix("efecto:") {
            Some(efecto) => v["efectos"] = json!({efecto: {"segundos": cuanto("da")?}}),
            None => v["suma"] = json!({q: cuanto("da")?}),
        }
    }
    if let Some(q) = e["si"][0].as_str() {
        let n = &e["si"][2];
        v["entre"] = json!({q: if e["si"][1] == true { json!([null, n]) } else { json!([n, null]) }});
    }
    leer_regla(&v).map(|_| v)
}

fn editar(archivo: Option<&str>, cambio: impl FnOnce(&mut Vec<Value>) -> Result<(), String>) -> Result<String, String> {
    let mut v = abrir(archivo)?;
    cambio(v["reglas"].as_array_mut().ok_or("«reglas» no es una lista")?)?;
    serde_json::to_string_pretty(&v).map_err(|e| e.to_string())
}

/// El archivo del usuario, siempre como `{"reglas": […]}`.
fn abrir(archivo: Option<&str>) -> Result<Value, String> {
    Ok(match archivo {
        None => json!({"reglas": []}),
        Some(t) => {
            leer_archivo(t).map_err(|e| format!("tu archivo de reglas está mal ({e}); no lo toco"))?;
            match serde_json::from_str::<Value>(t).map_err(|e| e.to_string())? {
                Value::Array(a) => json!({"reglas": a}),
                Value::Object(mut o) if o.contains_key("reglas") || o.contains_key("apagar") => {
                    o.entry("reglas").or_insert_with(|| json!([]));
                    Value::Object(o)
                }
                una => json!({"reglas": [una]}),
            }
        }
    })
}

#[cfg(test)]
#[path = "pruebas.rs"]
mod pruebas;
