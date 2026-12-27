use model::{Label, Labels};
use std::cell::{Cell, RefCell};
use sunbird::plugin::{
    gateway::{Filter, Payload, Subscription, subscribe},
    host::{defer, sleep},
    log::{Level, write},
    stores::{Cell as Field, sql},
    tweaks::{Held, take},
};

#[derive(sunbird_sdk::Settings)]
struct Options {
    #[setting(
        key = "serverListWidth",
        title = "Server list width (px)",
        default = 240.0,
        min = 80.0,
        max = 480.0,
        step = 1.0
    )]
    width: f64,
    #[setting(
        key = "serverElementHeight",
        title = "Row height (px)",
        default = 32.0,
        min = 16.0,
        max = 80.0,
        step = 1.0
    )]
    height: f64,
    #[setting(key = "showGuildIcon", title = "Show server icons", default = true)]
    icons: bool,
    #[setting(
        key = "showGuildBadge",
        title = "Show verified, partner and boost badges",
        default = true
    )]
    badges: bool,
}

#[derive(Clone, Copy, sunbird_sdk::Tag)]
enum Hook {
    Refresh,
}

thread_local! {
    static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
    static LABELS: RefCell<Labels> = RefCell::new(Labels::default());
    static SUBS: RefCell<Vec<Subscription>> = const { RefCell::new(Vec::new()) };
    static GENERATION: Cell<u64> = const { Cell::new(0) };
}

// Phoenix pads IDs to twenty digits. Keep them as strings through SQL to
// avoid losing precision and join the two tables by their indexed keys.
const GUILDS: &str = r#"
SELECT g.k, json_extract(CAST(g.v AS TEXT), '$.properties.name'),
       (SELECT group_concat(value) FROM json_each(CAST(g.v AS TEXT), '$.properties.features')),
       json_extract(CAST(g.v AS TEXT), '$.properties.premium_tier'),
       json_extract(CAST(s.v AS TEXT), '$.muted')
FROM guilds g LEFT JOIN user_guild_settings s ON s.k = g.k"#;

const DMS: &str = r#"
SELECT k, coalesce(nullif(json_extract(CAST(v AS TEXT), '$.name'), ''),
   (SELECT group_concat(coalesce(json_extract(value, '$.global_name'),json_extract(value, '$.username')), ', ')
    FROM json_each(CAST(channels.v AS TEXT), '$.recipients') WHERE type = 'object'))
FROM channels WHERE k GLOB '00000000000000000000:*'"#;

async fn read() -> Result<Labels, String> {
    let mut labels = Labels::default();
    for row in sql(GUILDS.into(), vec![]).await?.rows {
        if let [Field::Text(id), Field::Text(name), features, tier, muted] = row.as_slice()
            && let Ok(id) = id.parse()
        {
            let flags = match features {
                Field::Text(f) => f.as_str(),
                _ => "",
            };
            let tier = match tier {
                Field::Integer(t) => *t,
                _ => 0,
            };
            labels.guilds.insert(
                id,
                Label {
                    name: name.clone(),
                    badge: model::badge(flags, tier).into(),
                    muted: matches!(muted, Field::Integer(1)),
                },
            );
        }
    }
    let settings = sql(
        "SELECT v FROM user_settings_proto WHERE k='settings.preloaded'".into(),
        vec![],
    )
    .await;
    if let Ok(rows) = settings
        && let Some(Field::Blob(data)) = rows.rows.first().and_then(|r| r.first())
        && labels.read_folders(data).is_err()
    {
        write(Level::Warn, "Could not decode Phoenix folder names");
    }
    if let Ok(rows) = sql(DMS.into(), vec![]).await {
        for row in rows.rows {
            if let [Field::Text(key), Field::Text(name)] = row.as_slice()
                && let Some((_, id)) = key.split_once(':')
                && let Ok(id) = id.parse()
            {
                labels.dms.insert(
                    id,
                    Label {
                        name: name.clone(),
                        badge: String::new(),
                        muted: false,
                    },
                );
            }
        }
    }
    Ok(labels)
}

fn apply(options: Options) -> Result<(), String> {
    let encoded = LABELS
        .with_borrow(|labels| {
            serde_json::to_string(&(
                options.width.round() as u16,
                options.height.round() as u16,
                options.icons,
                options.badges,
                labels,
            ))
        })
        .map_err(|e| e.to_string())?;
    let held = take(&format!("named-servers:{encoded}")).map_err(|e| {
        format!(
            "Start Phoenix with the Display Servers as Channels runtime ({})",
            e.name()
        )
    })?;
    HELD.set(Some(held));
    Ok(())
}

fn schedule() {
    let generation = GENERATION.get().wrapping_add(1);
    GENERATION.set(generation);
    defer(Hook::Refresh.into(), generation);
}

struct DisplayServersAsChannels;

#[sunbird_sdk::plugin(
    platform: "desktop",
    grants: [gateway],
    settings: Options,
    tags: Hook,
    description: "Displays servers and folders as named rows in the native sidebar.",
    author: "Fredrik Storm",
    version: "0.1.0",
    enabled: true,
)]
impl Plugin for DisplayServersAsChannels {
    async fn init() -> Result<(), String> {
        let all = Filter {
            channel: None,
            guild: None,
            author: None,
        };
        let events = [
            "READY",
            "READY_SUPPLEMENTAL",
            "GUILD_CREATE",
            "GUILD_UPDATE",
            "GUILD_DELETE",
            "USER_GUILD_SETTINGS_UPDATE",
            "USER_SETTINGS_PROTO_UPDATE",
            "CHANNEL_CREATE",
            "CHANNEL_DELETE",
            "CHANNEL_UPDATE",
        ];
        SUBS.set(
            events
                .into_iter()
                .filter_map(|event| subscribe(Hook::Refresh.into(), event, all).ok())
                .collect(),
        );
        if let Ok(labels) = read().await {
            LABELS.set(labels);
        }
        apply(Options::load())?;
        schedule();
        Ok(())
    }

    async fn setting_changed(_key: OptionsKey, options: Options) {
        if let Err(error) = apply(options) {
            write(Level::Warn, &error);
        }
    }

    async fn account_switched(_user: u64) {
        LABELS.set(Labels::default());
        HELD.set(None);
        schedule();
    }

    async fn gateway_event(_tag: Hook, _payload: &Payload) {
        schedule();
    }

    async fn deferred(_tag: Hook, generation: u64) {
        // Wait for Phoenix to commit the gateway change. Coalesce bursts.
        sleep(650).await;
        if generation != GENERATION.get() {
            return;
        }
        let result = read().await;
        if generation != GENERATION.get() {
            return;
        }
        match result {
            Ok(labels)
                if !LABELS.with_borrow(|old| *old == labels)
                    || HELD.with_borrow(Option::is_none) =>
            {
                LABELS.set(labels);
                if let Err(error) = apply(Options::load()) {
                    write(Level::Warn, &error);
                }
            }
            Err(error) => write(Level::Warn, &error),
            _ => {}
        }
    }
}
