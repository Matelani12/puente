//! Puente: conecta mods nativos sin que ninguno enlace el código de otro.
//! Aquí solo se une el juego con el núcleo (ver CONTRATO.md).
mod auto;
mod formas;
mod idioma;
mod jei;
mod material;
mod menu;
mod nucleo;
mod propiedades;

use mod_api::{AddServerReloadListenersEvent, ClientHost, Command, CommandArgumentValue, CommandInvocation, CommandSource, DataPackFilesEvent, Hooks, HostRegistries, HostSide, ItemCraftedEvent, LivingDeathPostEvent, LivingEntityUseItemFinishEvent, PlayerDestroyedBlockEvent, PlayerRef, Registrar, RegisterCommandsEvent, RegistrationContext, RegistryKey, RegistryOptions, ReloadContext, ScreenClosingEvent, ScreenInitPostEvent, ServerHost, ServerStartedEvent, ServerStoppedEvent, ServerTickEvent, ServerTickPhase, TagsUpdateCause, TagsUpdatedEvent, Text};
use nucleo::Puerta;
use std::sync::Arc;

const PUERTA: RegistryKey<Puerta> = RegistryKey::new("puente:puerta_v1");

/// La puerta que cada mod deja en `<su id>:puerta_v1`.
fn buscar_puertas(host: &mut dyn ServerHost) -> Vec<(String, Puerta)> {
    let mut ids: Vec<String> = host.mods().ids().map(str::to_owned).collect();
    ids.sort();
    let mut puertas = Vec::new();
    for id in ids {
        if id == "puente" || !host.on(&id) {
            continue;
        }
        let registro: &'static str = Box::leak(format!("{id}:puerta_v1").into_boxed_str());
        let entrada = format!("{id}:puerta");
        if let Some(puerta) = host
            .registry(RegistryKey::<Puerta>::new(registro))
            .and_then(|r| r.by_id(&entrada).map(|(_, p)| p.clone()))
        {
            puertas.push((id, puerta));
        }
    }
    puertas
}

fn decir(host: &mut dyn ServerHost, source: &CommandSource, lineas: Vec<String>) {
    // Un bloque de comandos llenaría el registro.
    if !matches!(source, CommandSource::Player { .. } | CommandSource::Console { .. }) {
        return;
    }
    let en = idioma_de(source);
    for linea in lineas {
        let linea = idioma::decir(en, &linea);
        // La consola de un servidor lee el registro: con esto ya tiene su respuesta.
        log::info!("[puente] {linea}");
        let CommandSource::Player { player, .. } = source else { continue };
        if let Err(error) = player.tell(host, Text::literal(linea)) {
            log::warn!("puente: no se pudo escribir en el chat: {error:?}");
        }
    }
}

fn idioma_de(source: &CommandSource) -> bool {
    if let CommandSource::Player { player, .. } = source { idioma::de_jugador(player.uuid()) } else { idioma::de_la_maquina() }
}

fn argumento(command: &CommandInvocation, nombre: &str) -> String {
    match command.argument(nombre) {
        Some(CommandArgumentValue::String(t)) => t.clone(),
        _ => String::new(),
    }
}

#[derive(Default)]
struct Puente;

#[mod_api::sunrise_mod]
impl Hooks for Puente {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        log::info!("puente: registrado");
        r.declare_registry(PUERTA, RegistryOptions::new());
        r.register_entry(PUERTA, "puente:puerta", Arc::new(nucleo::puerta));
        propiedades::publicar(r);
        jei::publicar(r);
        jei::conexiones::registrar(r);
        formas::conversor::registrar(r);
        formas::panel::registrar(r);
        formas::jugador::registrar(r);
        formas::conectar::registrar(r);
        menu::registrar(r);
    }

    fn server_started(&self, host: &mut dyn ServerHost, _: &mut ServerStartedEvent) {
        let mut proveedores = buscar_puertas(host);
        proveedores.push(("puente".to_owned(), Arc::new(material::puerta)));
        let archivos = auto::archivos_de_excepciones(host);
        nucleo::arrancar(host, proveedores, archivos);
    }

    fn add_server_reload_listeners(&self, _: &dyn ReloadContext, event: &mut AddServerReloadListenersEvent<'_>) {
        auto::escuchar_recargas(event);
    }

    fn data_pack_files(&self, host: &mut dyn ServerHost, event: &mut DataPackFilesEvent<'_>) {
        event.files.extend(auto::calcular(host));
    }

    fn tags_updated(&self, _: &dyn ReloadContext, event: &mut TagsUpdatedEvent) {
        // Solo cuando carga el servidor; no cuando el cliente recibe sus etiquetas.
        if matches!(event.cause, TagsUpdateCause::ServerDataLoad { .. }) {
            nucleo::recargar();
        }
    }

    fn server_stopped(&self, _: &mut dyn ServerHost, _: &mut ServerStoppedEvent) {
        nucleo::parar();
        auto::parar();
        formas::parar();
        menu::parar();
    }

    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        if matches!(event.phase, ServerTickPhase::ServerTickStart { world_running: true }) {
            nucleo::pulso(host);
            formas::pulso(host);
            menu::pulso(host);
        }
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut mod_api::ClientTickPostEvent) {
        menu::conversor::turno(host);
        menu::jugador::turno(host);
        menu::conectar::turno(host);
    }

    fn screen_init_post(&self, host: &dyn ClientHost, event: &mut ScreenInitPostEvent<'_>) {
        menu::montar(host, event);
    }

    fn screen_closing(&self, host: &dyn ClientHost, event: &mut ScreenClosingEvent<'_>) {
        menu::cerrar(host, event.screen.mod_screen == Some("puente"));
    }

    fn living_death_post(&self, host: &mut dyn ServerHost, event: &mut LivingDeathPostEvent<'_>) {
        formas::juego::muerte(host, event);
    }

    fn player_destroyed_block(&self, host: HostSide, event: &mut PlayerDestroyedBlockEvent) {
        formas::juego::rotura(host, event);
    }

    fn living_entity_use_item_finish(&self, host: HostSide, event: &mut LivingEntityUseItemFinishEvent<'_>) {
        formas::juego::consumo(host, event);
    }

    /// La pantalla de cada jugador (y lo que viva en ella, como JEI) no ve lo que se añade al
    /// cargar el mundo: se pide que le lleguen los tipos con recetas calculadas.
    fn datapack_sync(&self, host: &mut dyn ServerHost, event: &mut mod_api::DatapackSyncEvent<'_>) {
        for tipo in auto::tipos_calculados() {
            if !event.recipe_types.contains(&tipo) {
                event.recipe_types.push(tipo);
            }
        }
        jei::conexiones::enviar(host, event.player);
    }

    /// Llega antes que `player_logged_in`.
    fn client_information_updated(&self, _: &mut dyn ServerHost, event: &mut mod_api::ClientInformationUpdatedEvent<'_>) {
        idioma::anotar(event.player, &event.new.language);
    }

    /// Al entrar, `datapack_sync` llega antes de que al jugador se le pueda mandar nada.
    fn player_logged_in(&self, host: &mut dyn ServerHost, event: &mut mod_api::PlayerLoggedInEvent<'_>) {
        if let Some(jugador) = host.players().server_players().into_iter().find(|j| j.uuid() == event.player) {
            jei::conexiones::enviar(host, jugador);
            auto::informe_en(host, idioma::de_jugador(event.player));
        }
    }

    fn item_crafted(&self, host: &mut dyn ServerHost, event: &mut ItemCraftedEvent<'_>) {
        formas::juego::fabricado(host, event);
    }

    fn register_commands(&self, _: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::new("puente").executes(|host: &mut dyn ServerHost, source: &CommandSource, _| {
            let mut lineas = nucleo::informe();
            lineas.extend(auto::resumen());
            lineas.extend(formas::resumen(host));
            decir(host, source, lineas);
            Ok(1)
        }));
        event.commands.push(Command::new("puente auto").executes(|host: &mut dyn ServerHost, source: &CommandSource, _| {
            decir(host, source, auto::lista());
            Ok(1)
        }));
        // Cada orden tiene su nombre en español y en inglés.
        for uso in ["puente porque", "puente why"] {
            event.commands.push(Command::new(uso).executes(|host: &mut dyn ServerHost, source: &CommandSource, _| {
                decir(host, source, auto::ayuda_de_porque());
                Ok(1)
            }));
        }
        for uso in ["puente porque <objeto:text>", "puente why <objeto:text>"] {
            event.commands.push(Command::new(uso).executes(|host: &mut dyn ServerHost, source: &CommandSource, command| {
                decir(host, source, auto::porque(&argumento(command, "objeto")));
                Ok(1)
            }));
        }
        for uso in ["puente mecanicas", "puente mechanics"] {
            event.commands.push(Command::new(uso).executes(|host: &mut dyn ServerHost, source: &CommandSource, _| {
                let lineas = formas::mecanicas(host);
                decir(host, source, lineas);
                Ok(1)
            }));
        }
        for uso in ["puente materiales", "puente materials"] {
            event.commands.push(Command::new(uso).executes(|host: &mut dyn ServerHost, source: &CommandSource, _| {
                let lineas = material::materiales(host);
                decir(host, source, lineas);
                Ok(1)
            }));
        }
        for uso in ["puente jugador", "puente player"] {
            event.commands.push(Command::new(uso).executes(|host: &mut dyn ServerHost, source: &CommandSource, _| {
                // Sin la pantalla (un puente más viejo), se cuenta en el chat.
                if let CommandSource::Player { player, .. } = source
                    && formas::jugador::abrir(host, *player)
                {
                    return Ok(1);
                }
                let lineas = formas::reglas(host, idioma_de(source));
                decir(host, source, lineas);
                Ok(1)
            }));
        }
        for uso in ["puente reglas", "puente rules"] {
            event.commands.push(Command::new(uso).executes(|host: &mut dyn ServerHost, source: &CommandSource, _| {
                let lineas = formas::reglas(host, idioma_de(source));
                decir(host, source, lineas);
                Ok(1)
            }));
        }
        // Como `/data`: ver y cambiar lo que guarda un bloque pide permiso de trucos.
        for uso in ["puente conecta", "puente connect"] {
            event.commands.push(Command::op(uso, 2).executes(|host: &mut dyn ServerHost, source: &CommandSource, _| {
                let CommandSource::Player { player, .. } = source else {
                    decir(host, source, vec!["Esa orden la tiene que dar un jugador".to_owned()]);
                    return Ok(1);
                };
                // Sin la pantalla (un puente más viejo), se cuenta en el chat.
                if !formas::conectar::abrir(host, *player) {
                    let lineas = formas::mirar::mira(host, *player).unwrap_or_else(|e| vec![e]);
                    decir(host, source, lineas);
                }
                Ok(1)
            }));
        }
        type Mira = fn(&mut dyn ServerHost, PlayerRef, &str) -> Result<Vec<String>, String>;
        let mirar: [(&str, Mira); 6] = [
            ("puente mira", |host, jugador, _| formas::mirar::mira(host, jugador)),
            ("puente look", |host, jugador, _| formas::mirar::mira(host, jugador)),
            ("puente adapta <orden:text>", formas::mirar::adapta),
            ("puente adapt <orden:text>", formas::mirar::adapta),
            ("puente desadapta <orden:text>", |host, _, orden| formas::mirar::olvida(host, orden)),
            ("puente unadapt <orden:text>", |host, _, orden| formas::mirar::olvida(host, orden)),
        ];
        for (uso, hace) in mirar {
            event.commands.push(Command::op(uso, 2).executes(move |host: &mut dyn ServerHost, source: &CommandSource, command: &CommandInvocation| {
                let lineas = match source {
                    CommandSource::Player { player, .. } => hace(host, *player, &argumento(command, "orden")).unwrap_or_else(|e| vec![e]),
                    _ => vec!["Esa orden la tiene que dar un jugador".to_owned()],
                };
                decir(host, source, lineas);
                Ok(1)
            }));
        }
        // Cambiar las reglas cambia el mundo de todos: pide permiso de trucos.
        type Escribe = fn(&str) -> Result<serde_json::Value, String>;
        let escribir: [(&str, Escribe); 4] = [
            ("puente une <orden:text>", formas::puro::escribir_une),
            ("puente link <orden:text>", formas::puro::escribir_une),
            ("puente convierte <orden:text>", formas::puro::escribir_convierte),
            ("puente convert <orden:text>", formas::puro::escribir_convierte),
        ];
        for (uso, escribe) in escribir {
            event.commands.push(Command::op(uso, 2).executes(move |host: &mut dyn ServerHost, source: &CommandSource, command: &CommandInvocation| {
                let orden = argumento(command, "orden");
                let lineas = formas::editar(host, idioma_de(source), |archivo| formas::puro::anadir(archivo, escribe(&orden)?));
                decir(host, source, lineas);
                Ok(1)
            }));
        }
        for uso in ["puente quita <numero:integer>", "puente remove <numero:integer>"] {
            event.commands.push(Command::op(uso, 2).executes(|host: &mut dyn ServerHost, source: &CommandSource, command: &CommandInvocation| {
                let n = match command.argument("numero") {
                    Some(CommandArgumentValue::Integer(n)) => usize::try_from(*n).unwrap_or(0),
                    _ => 0,
                };
                let lineas = formas::editar(host, idioma_de(source), |archivo| formas::puro::quitar(archivo, n));
                decir(host, source, lineas);
                Ok(1)
            }));
        }
    }
}
