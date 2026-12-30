//! Lo que se enseña, en el idioma de quien lo mira: español, o inglés para los demás.
//! El puente piensa y anota en español; aquí se traduce al enseñarlo. Lo que no está en la
//! tabla (ids, nombres que ponen los mods) sale tal cual. Sin nada del juego.
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

/// `segun!(en, "español {x}", "english {x}")`
macro_rules! segun {
    ($en:expr, $es:literal, $ingles:literal) => {
        if $en { format!($ingles) } else { format!($es) }
    };
}
pub(crate) use segun;

/// Si cada jugador prefiere el inglés.
static JUGADORES: LazyLock<Mutex<HashMap<u128, bool>>> = LazyLock::new(Mutex::default);

fn jugadores() -> std::sync::MutexGuard<'static, HashMap<u128, bool>> {
    JUGADORES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `es_es`, `es_mx`… son español; cualquier otro, inglés.
fn en_ingles_si(idioma: &str) -> bool {
    !idioma.to_ascii_lowercase().starts_with("es")
}

pub fn anotar(jugador: u128, idioma: &str) {
    jugadores().insert(jugador, en_ingles_si(idioma));
}

pub fn de_jugador(jugador: u128) -> bool {
    let suyo = jugadores().get(&jugador).copied();
    suyo.unwrap_or_else(de_la_maquina)
}

/// La consola de un servidor: el idioma del sistema.
pub fn de_la_maquina() -> bool {
    en_ingles_si(&std::env::var("LANG").unwrap_or_default())
}

pub fn decir(en: bool, texto: &str) -> String {
    if en { traducir(texto) } else { texto.to_owned() }
}

/// Se prueban en orden: lo concreto antes que lo general. Cada `{}` vale por cualquier texto, el más
/// corto posible, y también se traduce.
const FRASES: &[(&str, &str)] = &[
    // `/puente materiales`
    ("Materiales que otros mods pueden usar:", "Materials other mods can use:"),
    ("Ningún mod trae metales con etiqueta c:ingots", "No mod brings metals with a c:ingots tag"),
    ("- {}: sin herramientas propias", "- {}: no tools of its own"),
    ("- {}: dura {}, pica a {}, daño {}, nivel {}", "- {}: durability {}, mining speed {}, damage {}, level {}"),
    ("no se pudo recargar tras cambiar el menú: sal del mundo y vuelve a entrar", "could not reload after the menu change: leave the world and enter again"),
    // La pantalla del conversor
    ("Hecho: vale para todos los conversores", "Done: it works in every converter"),
    ("Quitada", "Removed"),
    // La pantalla del jugador
    ("Hecho: vale para todos los jugadores", "Done: it works for every player"),
    ("Esa regla la puso un mod: apágala", "A mod added that rule: turn it off instead"),
    ("Como espectador solo puedes mirar", "As a spectator you can only look"),
    ("no se cambia algo por lo mismo", "nothing is swapped for itself"),
    ("ya hay una conversión de eso en eso", "there is already a conversion between those"),
    ("No se puede: ir y volver daría cosas gratis", "Not possible: going there and back would give free things"),
    ("Esa regla ya no está", "That rule is gone"),
    ("Para eso hace falta tener los trucos activados", "That needs cheats turned on"),
    ("esa regla está apagada en tus archivos", "that rule is turned off in your files"),
    ("no se pudo guardar en el conversor", "could not save in the converter"),
    // La pantalla de conectar datos
    ("Hecho: ya sale en el conversor", "Done: it now shows in the converter"),
    ("Hecho: ya sale en las mecánicas del jugador", "Done: it now shows in Player mechanics"),
    ("Ese dato ya no está: mira otra vez la cosa", "That value is gone: look at the thing again"),
    ("Ese mod está apagado en el menú del puente", "That mod is turned off in the Puente menu"),
    ("Quitado", "Removed"),
    ("Maná", "Mana"),
    ("Calor", "Heat"),
    ("Frío", "Cold"),
    ("Agua", "Water"),
    ("Combustible", "Fuel"),
    ("Presión", "Pressure"),
    ("Progreso", "Progress"),
    ("Carga", "Charge"),
    ("Sed", "Thirst"),
    ("Cansancio", "Tiredness"),
    ("Potencia", "Power"),
    ("Puntos", "Points"),
    // Adaptadores
    ("«de» solo puede ser «jugador» o «marcador»", "«de» can only be «jugador» or «marcador»"),
    ("ya tienes un {}", "you already have a {}"),
    ("adaptador {} apagado: su mod no hace caso a los cambios", "adapter {} turned off: its mod ignores the changes"),
    ("adaptador {}: {}", "adapter {}: {}"),
    ("ese dato ya es {}: usa ese nombre", "that value is already {}: use that name"),
    ("ese dato ya es {}", "that value is already {}"),
    ("Mira un bloque de cerca y repite la orden", "Look at a block up close and repeat the command"),
    ("{} no guarda datos", "{} stores no data"),
    ("{} no guarda ningún número", "{} stores no numbers"),
    ("{} no guarda un número llamado «{}». Mira /puente mira", "{} stores no number called «{}». See /puente look"),
    ("Números que guarda {}:", "Numbers stored by {}:"),
    ("{} = {} (antes {}) → {}", "{} = {} (was {}) → {}"),
    ("{} = {} (antes {})", "{} = {} (was {})"),
    ("Usa el bloque y repite la orden: el número que cambie es el que buscas", "Use the block and repeat the command: the number that changes is the one you want"),
    ("Luego: /puente adapta <dato> <nombre> <máximo>", "Then: /puente adapt <value> <name> <maximum>"),
    ("Uso: /puente adapta <dato> <nombre> <máximo>", "Usage: /puente adapt <value> <name> <maximum>"),
    ("Hecho: {} de {} ahora es {}", "Done: {} of {} is now {}"),
    ("No dijiste un máximo: el bloque podría llenarse de más", "You gave no maximum: the block could be overfilled"),
    ("Ejemplo: /puente convierte {} puente:energia 1 10", "Example: /puente convert {} puente:energia 1 10"),
    ("Quitado: {}", "Removed: {}"),
    ("«{}» no vale como nombre: usa letras sin acento, números y _", "«{}» is not a valid name: use plain letters, numbers and _"),
    ("«{}» no vale como máximo", "«{}» is not a valid maximum"),
    ("puente-adaptadores.json está mal; no lo toco", "puente-adaptadores.json is wrong; leaving it alone"),
    ("puente-adaptadores.json está mal ({}); no lo toco", "puente-adaptadores.json is wrong ({}); leaving it alone"),
    ("ya tienes un {}: elige otro nombre, o quítalo con /puente desadapta", "you already have {}: pick another name, or remove it with /puente unadapt"),
    ("no tienes ningún {}", "you have no {}"),
    ("Esa orden la tiene que dar un jugador", "A player has to run that command"),
    ("«{}» debe ser un número entero, 0 o más", "«{}» must be a whole number, 0 or more"),
    ("«bloques» debe ser una lista de ids", "«bloques» must be a list of ids"),
    ("«dato» tiene un nombre que no vale", "«dato» has a name that is not valid"),
    // Órdenes
    ("Fallos anotados: {}", "Problems noted: {}"),
    ("Funciones: {}", "Functions: {}"),
    ("Tipos de datos: {}", "Kinds of data: {}"),
    ("Excepciones mal: {}", "Wrong exceptions file: {}"),
    ("Mods: {} ({} sí, {} no)", "Mods: {} ({} yes, {} no)"),
    ("Conexión automática: apagada", "Automatic connection: off"),
    ("Conexión automática: {} de {}; {} dudosos sin tocar ({} ms)", "Automatic connection: {} from {}; {} unsure, left alone ({} ms)"),
    ("Recetas calculadas: {}; etiquetas madre: {}", "Recipes worked out: {}; parent tags: {}"),
    ("Detalle: /puente auto · /puente porque <objeto>", "Details: /puente auto · /puente why <item>"),
    ("Detalle: /puente mecanicas · /puente reglas", "Details: /puente mechanics · /puente rules"),
    ("Uso: /puente porque <parte del id>. Ejemplo: /puente porque dust", "Usage: /puente why <part of the id>. Example: /puente why dust"),
    ("Uso: /puente une <suceso> <cosa> <cantidad>", "Usage: /puente link <event> <thing> <amount>"),
    ("Uso: /puente convierte <de> <a> <gasta> <da>", "Usage: /puente convert <from> <to> <spends> <gives>"),
    ("Aún no hay datos.", "No data yet."),
    ("… y {} más en sunrise-mods/puente-conexiones.txt", "… and {} more in sunrise-mods/puente-conexiones.txt"),
    ("… y {} más", "… and {} more"),
    ("Nada añadido ni descartado con «{}»: ya venía etiquetado o su nombre no dice qué es.", "Nothing added or rejected with “{}”: it was already tagged, or its name does not say what it is."),
    ("Reglas: {} en marcha, {} esperando a su mod, {} mal", "Rules: {} running, {} waiting for their mod, {} wrong"),
    ("No hay reglas. Ejemplo: /puente une puente:matar puente:comida 1", "There are no rules. Example: /puente link puente:matar puente:comida 1"),
    ("Guardado en sunrise-mods/puente-reglas.json", "Saved in sunrise-mods/puente-reglas.json"),
    ("Del jugador:", "Of the player:"),
    ("De bloques y lugares:", "Of blocks and places:"),
    ("fluido:<id> y objeto:<id> (en tanques y cofres)", "fluido:<id> (fluid) and objeto:<id> (item), in tanks and chests"),
    ("Sucesos:", "Events:"),
    ("Valores de objetos:", "Item values:"),
    ("Mal: {}", "Wrong: {}"),
    ("Espera: {}: falta {}", "Waiting: {}: missing {}"),
    ("Sí: {}", "Yes: {}"),
    ("Tuya {}: {}", "Yours {}: {}"),
    ("Tuya {}", "Yours {}"),
    ("Detrás: {} ({}). Delante: {} ({}).", "Behind: {} ({}). In front: {} ({})."),
    ("Ninguna regla une lo que hay detrás con lo que hay delante. Mira /puente reglas", "No rule joins what is behind with what is in front. See /puente rules"),
    // El archivo
    ("Etiquetas añadidas:", "Tags added:"),
    ("Etiquetas madre completadas:", "Parent tags completed:"),
    ("Recetas calculadas:", "Recipes worked out:"),
    ("Recetas que no se calcularon:", "Recipes not worked out:"),
    ("Sin tocar:", "Left alone:"),
    // Lo que pone el puente
    ("Energía", "Energy"),
    ("Vida", "Health"),
    ("Comida", "Food"),
    ("Niveles de experiencia", "Experience levels"),
    ("Matar una criatura", "Kill a creature"),
    ("Romper un bloque", "Break a block"),
    ("Comer o beber algo", "Eat or drink something"),
    ("Fabricar en la mesa", "Craft at the table"),
    // Por qué se conectó algo, o no
    ("apagado por las excepciones", "switched off by the exceptions"),
    ("mod apagado por las excepciones", "mod switched off by the exceptions"),
    ("objeto apagado por las excepciones", "item switched off by the exceptions"),
    ("etiqueta {} apagada por las excepciones", "tag {} switched off by the exceptions"),
    ("ya está en {}, que dice otra cosa", "already in {}, which says otherwise"),
    ("ya está en {}", "already in {}"),
    ("ya venía etiquetado", "it was already tagged"),
    ("horno: {}", "furnace: {}"),
    ("receta: sale de {}, que ya es de la familia", "recipe: made from {}, already in the family"),
    ("receta: {}", "recipe: {}"),
    ("nombre + material conocido ({}); señal débil", "name + known material ({}); weak sign"),
    ("el nombre dice dos cosas", "the name says two things"),
    ("se fabrica ({} de una vez) con el mismo material: daría de más", "made ({} at a time) from the same material: it would give too much"),
    ("salen {} tablones de {} tronco", "{} planks come from {} log"),
    ("los tablones vuelven a ser tronco con ganancia", "the planks turn back into logs at a profit"),
    ("se llama como {} pero no es un bloque", "named like {} but not a block"),
    ("se llama como {} pero nada más lo confirma", "named like {} but nothing else confirms it"),
    ("la receta {} da {} polvos de {}: daría de más", "recipe {} gives {} dusts from {}: it would give too much"),
    ("la receta {} saca de más de {}", "recipe {} gets too much out of {}"),
    ("la receta {} hace {} con menos material", "recipe {} makes {} with less material"),
    ("solo se hace de otra cosa, que puede valer menos", "only made from something else, which may be worth less"),
    ("tipo del juego", "the game's own kind"),
    ("hay un objeto con el nombre del tipo", "there is an item named like the kind"),
    ("como {} ({} materiales): {}", "like {} ({} materials): {}"),
    ("como {} ({}): {}", "like {} ({}): {}"),
    ("{} y {} comparten {} aleaciones", "{} and {} share {} alloys"),
    // Cosas que fallaron
    ("el anuncio no es JSON", "the announcement is not JSON"),
    ("el anuncio no dice el contrato", "the announcement does not say its contract"),
    ("el anuncio no lleva su id «{}»", "the announcement lacks its id “{}”"),
    ("contrato {}; este puente habla {}", "contract {}; this bridge speaks {}"),
    ("un dato no dice su versión", "a piece of data does not say its version"),
    ("un servicio no dice su firma", "a function does not say its signature"),
    ("un servicio no dice su versión", "a function does not say its version"),
    ("hay un nombre sin la forma id:nombre", "a name does not have the form id:name"),
    ("la respuesta no es JSON", "the answer is not JSON"),
    ("la petición no es JSON", "the request is not JSON"),
    ("«datos» no devolvió una lista", "“datos” did not return a list"),
    ("hay una entrada sin id", "an entry has no id"),
    ("id repetido: {}", "repeated id: {}"),
    ("no es JSON: línea {}", "not JSON: line {}"),
    ("no es JSON: {}", "not JSON: {}"),
    ("no es JSON", "not JSON"),
    ("no es un objeto JSON", "not a JSON object"),
    ("clave desconocida: {}", "unknown key: {}"),
    ("«{}» solo admite textos", "“{}” only takes texts"),
    ("cada entrada necesita «tipo» e «id»", "each entry needs “tipo” and “id”"),
    ("cortado: más de {} llamadas anidadas", "cut off: more than {} nested calls"),
    ("cortado: más de {} llamadas en una petición", "cut off: more than {} calls in one request"),
    ("el puente no conoce la operación «{}»", "the bridge does not know the operation “{}”"),
    ("el puente aún no está listo: espera el aviso {}", "the bridge is not ready yet: wait for the notice {}"),
    ("el puente aún no está listo", "the bridge is not ready yet"),
    ("el puente como mod no conoce «{}»", "the bridge as a mod does not know “{}”"),
    ("el puente no ofrece {}", "the bridge does not offer {}"),
    ("registro de objetos", "item registry"),
    ("las etiquetas aún no están cargadas", "the tags are not loaded yet"),
    ("nadie ofrece {}", "nobody offers {}"),
    ("quien llama", "the caller"),
    ("no conozco la operación «{}»", "unknown operation “{}”"),
    ("con «pos» falta «dimension»", "“pos” needs “dimension”"),
    ("«pos» debe ser [x, y, z]", "“pos” must be [x, y, z]"),
    ("«jugador» no es un UUID", "“jugador” is not a UUID"),
    ("no existe el efecto {}", "there is no effect {}"),
    ("no existe el fluido {}", "there is no fluid {}"),
    ("no existe el objeto {}", "there is no item {}"),
    ("no existe la estación {}", "there is no station {}"),
    ("la etiqueta {} no existe o está vacía", "tag {} does not exist or is empty"),
    ("no existe {}", "there is no {}"),
    ("está en dos formas a la vez; vale la primera", "it is in two forms at once; the first one counts"),
    ("reglas de {}: {}", "rules of {}: {}"),
    ("hay más de {} reglas; las demás no se usan", "there are more than {} rules; the rest are not used"),
    ("la regla {} falló: {}", "rule {} failed: {}"),
    ("la respuesta no dice «{}»", "the answer does not say “{}”"),
    ("se pidió sumar {} y dice que sumó {}", "asked to add {} and it says it added {}"),
    ("«donde» no puede ser «{}»", "“donde” cannot be “{}”"),
    // Reglas mal escritas
    ("la cantidad no puede ser 0", "the amount cannot be 0"),
    ("la cantidad", "the amount"),
    ("el efecto", "the effect"),
    ("la regla no hace nada: le falta «suma», «paga» o «efectos»", "the rule does nothing: it lacks “suma”, “paga” or “efectos”"),
    ("la regla debe llevar «al_ocurrir», «cada_segundos» o «convierte» (solo uno)", "the rule must have “al_ocurrir”, “cada_segundos” or “convierte” (just one)"),
    ("la regla", "the rule"),
    ("la conversión", "the conversion"),
    ("el archivo", "the file"),
    ("«por» debe ser un número distinto de 0", "“por” must be a number other than 0"),
    ("«da» debe ser [cuánto gasta, cuánto da]", "“da” must be [how much it spends, how much it gives]"),
    ("«{}» debe ser [mínimo, máximo]; uno puede ser null", "“{}” must be [minimum, maximum]; one can be null"),
    ("«{}» debe ser un texto, una lista o min/max", "“{}” must be a text, a list or min/max"),
    ("«{}»: min y max deben ser números", "“{}”: min and max must be numbers"),
    ("«{}» necesita min o max", "“{}” needs min or max"),
    ("«{}» no es una lista de textos", "“{}” is not a list of texts"),
    ("«{}» no es una lista", "“{}” is not a list"),
    ("«{}» no puede ser negativo", "“{}” cannot be negative"),
    ("«{}» solo lleva textos", "“{}” only takes texts"),
    ("«{}» no es un número entero", "“{}” is not a whole number"),
    ("«{}» no tiene la forma mod:nombre", "“{}” does not have the form mod:name"),
    ("no se convierte algo en lo mismo", "nothing is converted into itself"),
    ("no es una regla ni una lista de reglas", "neither a rule nor a list of rules"),
    ("con las otras reglas, ir de {} a {} y volver daría recursos gratis", "with the other rules, going from {} to {} and back would give free resources"),
    ("esa regla ya está", "that rule is already there"),
    ("no hay regla tuya con el número {}", "you have no rule number {}"),
    ("tu archivo de reglas está mal ({}); no lo toco", "your rules file is wrong ({}); left as it is"),
    ("falta «{}»", "“{}” is missing"),
    // Recetas declaradas por los mods
    ("cada parte es un objeto", "each part is an object"),
    ("cada parte lleva exactamente uno de item, etiqueta o fluido", "each part has exactly one of item, etiqueta or fluido"),
    ("«{}» no es un texto", "“{}” is not a text"),
    ("id mal escrito: «{}» (falta el mod delante)", "badly written id: “{}” (the mod is missing in front)"),
    ("«{}» fuera de {}", "“{}” outside {}"),
    ("«{}» tiene más de {} letras", "“{}” has more than {} letters"),
    ("«{}» tiene más de {}", "“{}” has more than {}"),
    ("más de {} bytes", "more than {} bytes"),
    ("estación mal escrita: «{}»", "badly written station: “{}”"),
    ("sin «{}»", "without “{}”"),
    // Empiezan por cualquier cosa: al final, y de más a menos concretas
    ("{} y {} no se entienden en {}: pide {} v{}; {}", "{} and {} do not understand each other on {}: it asks for {} v{}; {}"),
    ("{} falló al avisarle: {}", "{} failed on being told: {}"),
    ("{} falló en datos de {}: {}", "{} failed giving {}: {}"),
    ("{} falló con el aviso {}: {}", "{} failed on the notice {}: {}"),
    ("{} falló en {}: {}", "{} failed at {}: {}"),
    ("{} no aceptó deshacer un cambio: faltan {}", "{} would not undo a change: {} missing"),
    ("{} no cumplió lo ensayado", "{} did not do what it said it would"),
    ("{} ofrece {}; se pidió {}", "{} offers {}; {} was asked for"),
    ("{} ofrece {}", "{} offers {}"),
    ("{} está apagado por las excepciones", "{} is switched off by the exceptions"),
    ("{} es del jugador: para eso usa «paga» y «suma»", "{} belongs to the player: use “paga” and “suma” for that"),
    ("{} no es una cantidad", "{} is not an amount"),
    ("{} no es un objeto {…}", "{} is not an object {…}"),
    ("{} tiene más de {} cosas", "{} has more than {} things"),
    ("{} no conoce «{}»; valen: {}", "{} does not know “{}”; use: {}"),
    ("{} debe ser un entero entre {} y {}", "{} must be a whole number between {} and {}"),
    ("{} hoy pide más material: saldría más barato", "{} takes more material today: it would come out cheaper"),
    ("{} con {}: {}", "{} with {}: {}"),
    ("su familia no está de acuerdo en cantidades o campos", "its family does not agree on amounts or fields"),
    ("no hay un objeto registrado para lo que saldría", "there is no item for what would come out"),
    ("las aleaciones de esa máquina no están de acuerdo en los demás campos", "that machine's alloys do not agree on the other fields"),
    ("no se sabe cómo escribe esa máquina las cantidades", "it is not known how that machine writes amounts"),
    ("{}: no es 9 a 1", "{}: not 9 to 1"),
    ("{}: no es 1 a 9", "{}: not 1 to 9"),
    ("{}: sin tocar, {}", "{}: left alone, {}"),
    ("{} ({}): {} objetos", "{} ({}): {} items"),
    ("{} ({})", "{} ({})"),
    ("{}: {}", "{}: {}"),
    ("{} objetos", "{} items"),
    ("{} objeto", "{} item"),
    ("«{}»", "“{}”"),
];

/// Los trozos de `texto` que caen en los `{}` de `plantilla`, o nada si no encaja.
fn huecos<'t>(plantilla: &str, texto: &'t str) -> Option<Vec<&'t str>> {
    let mut fijos = plantilla.split("{}");
    let mut queda = texto.strip_prefix(fijos.next()?)?;
    let mut fijos = fijos.peekable();
    let mut dentro = Vec::new();
    while let Some(fijo) = fijos.next() {
        let (hueco, resto) = if fijos.peek().is_none() { (queda.strip_suffix(fijo)?, "") } else { queda.split_once(fijo)? };
        if hueco.is_empty() {
            return None;
        }
        dentro.push(hueco);
        queda = resto;
    }
    queda.is_empty().then_some(dentro)
}

fn traducir(texto: &str) -> String {
    let limpio = texto.trim_start();
    let margen = &texto[..texto.len() - limpio.len()];
    for (es, en) in FRASES {
        let Some(dentro) = huecos(es, limpio) else { continue };
        let mut dentro = dentro.into_iter();
        let mut sale = margen.to_owned();
        for (i, fijo) in en.split("{}").enumerate() {
            if i > 0 {
                sale += &dentro.next().map(traducir).unwrap_or_default();
            }
            sale += fijo;
        }
        return sale;
    }
    texto.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frases_enteras() {
        assert_eq!(
            traducir("adaptador a:b apagado: su mod no hace caso a los cambios"),
            "adapter a:b turned off: its mod ignores the changes"
        );
        for (es, en) in [
            ("Conexión automática: 14 objetos de 2 mods; 70 dudosos sin tocar (44 ms)", "Automatic connection: 14 items from 2 mods; 70 unsure, left alone (44 ms)"),
            ("Mal: Tuya 2: falta «suma»", "Wrong: Yours 2: “suma” is missing"),
            ("Mal: a:b: la cantidad debe ser un entero entre 1 y 9", "Wrong: a:b: the amount must be a whole number between 1 and 9"),
            ("a:tin → c:ingots/tin (horno: a:raw → a:tin)", "a:tin → c:ingots/tin (furnace: a:raw → a:tin)"),
            (" puente:vida (Vida)", " puente:vida (Health)"),
            (" Water = 4 (antes 3) → a:b", " Water = 4 (was 3) → a:b"),
            (" Water = 4 (antes 3)", " Water = 4 (was 3)"),
            (" magia:poder (Poder): 34 objetos", " magia:poder (Poder): 34 items"),
            ("a:x con c:y: no hay un objeto registrado para lo que saldría", "a:x with c:y: there is no item for what would come out"),
            ("a:x: sin tocar, se llama como dust pero nada más lo confirma", "a:x: left alone, named like dust but nothing else confirms it"),
        ] {
            assert_eq!(decir(true, es), en);
            assert_eq!(decir(false, es), es);
        }
        assert_eq!(traducir("mi_mod:calma"), "mi_mod:calma");
        assert!(!en_ingles_si("es_mx") && en_ingles_si("en_us") && en_ingles_si("pt_br"));
    }

    /// Lo que está entre comillas en una línea de código, con cada `{…}` como `{}`.
    fn textos(linea: &str) -> Vec<String> {
        let mut salen = Vec::new();
        let mut letras = linea.chars().peekable();
        while let Some(c) = letras.next() {
            if c != '"' {
                continue;
            }
            let mut t = String::new();
            while let Some(c) = letras.next().filter(|c| *c != '"') {
                match c {
                    '\\' => drop(letras.next()),
                    '{' | '}' if letras.peek() == Some(&c) => t.extend(letras.next()),
                    '{' => {
                        while letras.next().is_some_and(|c| c != '}') {}
                        t += "X7";
                    }
                    _ => t.push(c),
                }
            }
            salen.push(t);
        }
        salen
    }

    /// Piezas de un texto que se traduce entero, o que ya van en su idioma.
    const TROZOS: [&str; 4] = ["con las otras reglas", "X7 con X7", "«X7» X7", " and "];

    /// Un texto nuevo sin traducir hace fallar esta prueba.
    #[test]
    fn todo_tiene_traduccion() {
        let aqui = std::path::Path::new(file!()).parent().unwrap();
        let mut faltan = Vec::new();
        let mut vistos = 0;
        for archivo in ["lib", "material", "nucleo/mod", "nucleo/puro", "auto/mod", "auto/puro", "auto/varias", "formas/mod", "formas/puro", "formas/juego", "formas/conversor", "formas/panel", "formas/jugador", "formas/conectar", "formas/mirar", "jei/mod", "jei/datos", "jei/conexiones"] {
            let codigo = std::fs::read_to_string(aqui.join(format!("{archivo}.rs"))).unwrap();
            for (n, linea) in codigo.lines().enumerate().take_while(|(_, l)| !l.starts_with("#[cfg(test)]")) {
                if linea.trim_start().starts_with("//") || ["log::", "segun!", "Command::", "[(\"puente"].iter().any(|x| linea.contains(x)) {
                    continue;
                }
                for t in textos(linea) {
                    let palabras = t.split(' ').filter(|p| p.len() > 2 && p.chars().all(char::is_alphabetic)).count();
                    let espanol = t.contains(|c| "áéíóúñ«".contains(c)) || (palabras > 0 && t.contains(' '));
                    if espanol && !t.starts_with("puente") && !t.contains('⟦') && !TROZOS.contains(&t.as_str()) {
                        vistos += 1;
                        if traducir(&t) == t {
                            faltan.push(format!("{archivo}:{}: {t}", n + 1));
                        }
                    }
                }
            }
        }
        assert!(vistos > 150, "solo {vistos}");
        assert!(faltan.is_empty(), "sin traducir:\n{}", faltan.join("\n"));
    }
}
