//! DataCenter Tycoon — clean rebuild (Rust + Bevy + WebAssembly).
//!
//! First-person garage datacenter builder: buy racks at floor pads, place
//! them with a ghost preview, install hardware (blades / storage / GPUs),
//! connect power from the breaker panel, earn $/s, pay for electricity.
//!
//! The displayed version is read at runtime from the `VERSION` file next to
//! the game (see `window.__getVersion` in index.html on web, or the file on
//! disk natively). It is never hardcoded. See VERSIONING.md.

use bevy::input::mouse::MouseMotion;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, PrimaryWindow};
use std::collections::HashMap;

// ---------------------------------------------------------------------------
// Version (runtime — never hardcode)
// ---------------------------------------------------------------------------

#[derive(Resource, Clone)]
struct GameVersion(String);

fn format_version(v: &str) -> String { format!("Version {v}") }

fn initial_version() -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Native: read VERSION from the working dir / manifest dir.
        for p in ["VERSION", concat!(env!("CARGO_MANIFEST_DIR"), "/VERSION")] {
            if let Ok(t) = std::fs::read_to_string(p) {
                let t = t.trim();
                if !t.is_empty() { return t.to_string(); }
            }
        }
        "unknown".to_string()
    }
    #[cfg(target_arch = "wasm32")]
    { "…".to_string() }
}

/// Poll `window.__versionStr` (index.html fetches VERSION) until it lands.
fn poll_version(mut ver: ResMut<GameVersion>) {
    if ver.0 != "…" { return; }
    #[cfg(target_arch = "wasm32")]
    {
        if let Ok(v) = js_sys::eval("window.__versionStr") {
            if let Some(s) = v.as_string() {
                if !s.is_empty() { ver.0 = s; }
            }
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    { ver.0 = initial_version(); }
}

fn update_version_labels(ver: Res<GameVersion>, mut q: Query<&mut Text, With<VersionLabel>>) {
    if ver.0 == "…" { return; }
    for mut t in &mut q { **t = format_version(&ver.0); }
}

// ---------------------------------------------------------------------------
// States, economy, catalogue
// ---------------------------------------------------------------------------

#[derive(States, Debug, Clone, PartialEq, Eq, Hash, Default)]
enum GameState {
    #[default]
    MainMenu,
    Playing,
    Paused,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum HardwareKind { Blade, Storage, Gpu }

impl HardwareKind {
    fn name(&self) -> &'static str {
        match self {
            Self::Blade => "Server Blade",
            Self::Storage => "Storage Array",
            Self::Gpu => "GPU Node",
        }
    }
    fn cost(&self) -> f64 { match self { Self::Blade => 800.0, Self::Storage => 600.0, Self::Gpu => 1800.0 } }
    fn income(&self) -> f64 { match self { Self::Blade => 3.0, Self::Storage => 2.0, Self::Gpu => 7.0 } }
    fn draw_kw(&self) -> f64 { match self { Self::Blade => 0.40, Self::Storage => 0.25, Self::Gpu => 0.80 } }
    fn color(&self) -> Color {
        match self {
            Self::Blade => Color::srgb(0.35, 0.55, 0.85),
            Self::Storage => Color::srgb(0.85, 0.55, 0.25),
            Self::Gpu => Color::srgb(0.45, 0.85, 0.45),
        }
    }
    fn size(&self) -> Vec3 {
        match self {
            Self::Blade => Vec3::new(0.62, 0.16, 0.55),
            Self::Storage => Vec3::new(0.62, 0.24, 0.55),
            Self::Gpu => Vec3::new(0.62, 0.28, 0.55),
        }
    }
}

const RACK_COST: f64 = 1200.0;
const RACK_SLOTS: usize = 6;
const POWER_COST_BASE: f64 = 1000.0;
const ELEC_PER_KW_SEC: f64 = 0.30;
const START_MONEY: f64 = 4000.0;
const ROOM_X: f32 = 8.0;
const ROOM_Z: f32 = 6.0;
const WALL_H: f32 = 3.6;
const PLAYER_R: f32 = 0.35;
const PLAYER_SPEED: f32 = 4.2;
const SPRINT_SPEED: f32 = 7.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PadKind { Rack, Blade, Storage, Gpu, Power }

impl PadKind {
    fn label(&self) -> &'static str {
        match self {
            Self::Rack => "Buy Rack (then click to place)",
            Self::Blade => "Buy Server Blade — $800",
            Self::Storage => "Buy Storage Array — $600",
            Self::Gpu => "Buy GPU Node — $1800",
            Self::Power => "Upgrade Breaker (+2 kW)",
        }
    }
    fn cost_label(&self, econ: &Economy) -> f64 {
        match self {
            Self::Rack => RACK_COST,
            Self::Blade => HardwareKind::Blade.cost(),
            Self::Storage => HardwareKind::Storage.cost(),
            Self::Gpu => HardwareKind::Gpu.cost(),
            Self::Power => econ.power_cost(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PlaceKind { Rack, Hardware(HardwareKind) }

#[derive(Resource)]
struct Economy {
    money: f64,
    capacity_kw: f64,
    power_level: u32,
    last_income: f64,
    last_elec_cost: f64,
    total_earned: f64,
    tick_accum: f64,
}

impl Default for Economy {
    fn default() -> Self {
        Self { money: START_MONEY, capacity_kw: 2.0, power_level: 0,
               last_income: 0.0, last_elec_cost: 0.0, total_earned: 0.0, tick_accum: 0.0 }
    }
}

impl Economy {
    fn power_cost(&self) -> f64 { POWER_COST_BASE * (1.6f64).powi(self.power_level as i32) }
}

// ---------------------------------------------------------------------------
// Components & resources
// ---------------------------------------------------------------------------

/// Marker for the player camera. Yaw/pitch live in the PlayerLook resource
/// (see player_look) — this component only identifies the camera entity.
#[derive(Component)]
struct Player;

#[derive(Component)]
struct Rack { id: u32, slots: [Option<HardwareKind>; RACK_SLOTS], manually_on: bool, powered: bool }

#[derive(Component)]
struct RackLed(u32);

#[derive(Component)]
struct PurchasePad { kind: PadKind }

#[derive(Component)]
struct BreakerPanel;

#[derive(Component)]
struct GhostPreview;

#[derive(Component)]
struct HudMoney;
#[derive(Component)]
struct HudStats;
#[derive(Component)]
struct HudPrompt;
#[derive(Component)]
struct HudRoot;
#[derive(Component)]
struct TouchRoot;
#[derive(Component)]
struct VersionLabel;
#[derive(Component)]
struct MenuRoot;
#[derive(Component)]
struct PauseRoot;
#[derive(Component)]
struct MenuButtonId(&'static str);
#[derive(Component)]
struct TouchDir(Vec2);
#[derive(Component)]
struct TouchMove(Vec2);

#[derive(Resource, Default)]
struct BuildState {
    placing: Option<PlaceKind>,
    ghost_valid: bool,
    ghost_pos: Vec3,
    ghost_yaw: f32,
    target_rack: Option<Entity>,
    target_pad: Option<PadKind>,
    target_breaker: bool,
    next_rack_id: u32,
}

#[derive(Resource, Default)]
struct WorldState {
    breaker_pos: Vec3,
    obstacles: Vec<(f32, f32, f32, f32)>, // minx, maxx, minz, maxz
    rack_positions: Vec<(f32, f32)>,      // refreshed each frame from rack entities
    player_pos: Vec3,                    // snapshot of camera position (for systems that also write Transform)
    autotest: bool,
    autotest_step: u32,
    autotest_timer: f32,
}

/// Snapshot rack transforms + player position into WorldState so other
/// systems never need a second (conflicting) &Transform query alongside
/// the camera's/ghost's &mut Transform. Bevy panics (B0001) when one
/// system reads Transform while writing it — even via two different
/// queries — so cross-system data travels through this resource instead.
fn refresh_snapshots(
    racks: Query<&Transform, With<Rack>>,
    player: Query<&Transform, With<Player>>,
    mut world: ResMut<WorldState>,
) {
    world.rack_positions = racks.iter().map(|t| (t.translation.x, t.translation.z)).collect();
    if let Ok(tf) = player.single() { world.player_pos = tf.translation; }
}

fn detect_autotest(mut world: ResMut<WorldState>) {
    #[cfg(target_arch = "wasm32")]
    {
        if let Ok(search) = js_sys::eval("location.search") {
            if let Some(s) = search.as_string() {
                if s.contains("autotest") { world.autotest = true; }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

fn main() {
    #[cfg(target_arch = "wasm32")]
    std::panic::set_hook(Box::new(|info| {
        web_sys::console::error_1(&wasm_bindgen::JsValue::from_str(&format!("panic: {info}")));
    }));

    App::new()
        .add_plugins(
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "DataCenter Tycoon".into(),
                    canvas: Some("#bevy".into()),
                    fit_canvas_to_parent: true,
                    ..default()
                }),
                ..default()
            }),
        )
        .init_state::<GameState>()
        .insert_resource(ClearColor(Color::srgb(0.05, 0.06, 0.09)))
        .insert_resource(AmbientLight { color: Color::srgb(0.75, 0.82, 0.95), brightness: 0.55, ..default() })
        .insert_resource(GameVersion(initial_version()))
        .insert_resource(Economy::default())
        .insert_resource(BuildState::default())
        .insert_resource(WorldState { breaker_pos: Vec3::new(2.0, 1.6, -5.75), ..default() })
        .insert_resource(PlayerLook::default())
        .add_systems(Startup, (setup_world, setup_camera, spawn_main_menu, detect_autotest))
        .add_systems(Update, (
            poll_version,
            update_version_labels,
            main_menu_buttons.run_if(in_state(GameState::MainMenu)),
            pause_buttons.run_if(in_state(GameState::Paused)),
            escape_key,
            player_look.run_if(in_state(GameState::Playing)),
            apply_look.run_if(in_state(GameState::Playing)),
            refresh_snapshots.run_if(in_state(GameState::Playing)),
            player_move.run_if(in_state(GameState::Playing)),
            touch_buttons.run_if(in_state(GameState::Playing)),
            targeting.run_if(in_state(GameState::Playing)),
            ghost_update.run_if(in_state(GameState::Playing)),
            confirm_action.run_if(in_state(GameState::Playing)),
            toggle_rack_power.run_if(in_state(GameState::Playing)),
            economy_tick.run_if(in_state(GameState::Playing)),
            autotest_driver,
            update_hud.run_if(in_state(GameState::Playing)),
            mark_ready,
        ).chain())
        .add_systems(OnEnter(GameState::Playing), (enter_playing, spawn_hud))
        .add_systems(OnExit(GameState::Playing), despawn_hud)
        .add_systems(OnEnter(GameState::Paused), pause_enter)
        .add_systems(OnExit(GameState::Paused), pause_exit)
        .add_systems(OnExit(GameState::MainMenu), clear_main_menu)
        .run();
}

// ---------------------------------------------------------------------------
// Spawn helpers
// ---------------------------------------------------------------------------

fn led_mat(mats: &mut Assets<StandardMaterial>, color: Color) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial {
        base_color: color,
        emissive: color.to_linear() * 2.2,
        ..default()
    })
}

fn plain_mat(mats: &mut Assets<StandardMaterial>, color: Color, metallic: f32, rough: f32) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial { base_color: color, metallic, perceptual_roughness: rough, ..default() })
}

fn box_at(
    commands: &mut Commands, meshes: &mut Assets<Mesh>, mat: Handle<StandardMaterial>,
    size: Vec3, pos: Vec3, yaw: f32,
) -> Entity {
    let mesh = meshes.add(Cuboid::new(size.x, size.y, size.z));
    commands.spawn((
        Mesh3d(mesh), MeshMaterial3d(mat),
        Transform::from_xyz(pos.x, pos.y, pos.z).with_rotation(Quat::from_rotation_y(yaw)),
    )).id()
}

fn spawn_cable(
    commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>,
    a: Vec3, b: Vec3,
) {
    let mid = (a + b) * 0.5 - Vec3::Y * 0.18;
    for (p, q) in [(a, mid), (mid, b)] {
        let d = q - p;
        let len = d.length();
        let mesh = meshes.add(Cylinder::new(0.022, len));
        let mat = plain_mat(mats, Color::srgb(0.08, 0.08, 0.1), 0.0, 0.7);
        commands.spawn((
            Mesh3d(mesh), MeshMaterial3d(mat),
            Transform { translation: (p + q) * 0.5, rotation: Quat::from_rotation_arc(Vec3::Y, d.normalize()), scale: Vec3::ONE },
        ));
    }
}

fn cable_for_rack(
    commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>,
    world: &WorldState, rack_pos: Vec3,
) {
    let a = Vec3::new(world.breaker_pos.x, WALL_H - 0.5, world.breaker_pos.z + 0.55);
    let b = Vec3::new(rack_pos.x, WALL_H - 0.55, rack_pos.z);
    spawn_cable(commands, meshes, mats, a, b);
    spawn_cable(commands, meshes, mats, b, Vec3::new(rack_pos.x, 2.05, rack_pos.z));
}

// ---------------------------------------------------------------------------
// World building: the garage
// ---------------------------------------------------------------------------

fn setup_world(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut world_state: ResMut<WorldState>,
) {
    let concrete = plain_mat(&mut mats, Color::srgb(0.42, 0.43, 0.45), 0.05, 0.95);
    let concrete_dark = plain_mat(&mut mats, Color::srgb(0.30, 0.30, 0.32), 0.05, 0.95);
    let wall = plain_mat(&mut mats, Color::srgb(0.55, 0.58, 0.62), 0.02, 0.9);
    let wall_low = plain_mat(&mut mats, Color::srgb(0.38, 0.42, 0.46), 0.02, 0.9);
    let steel = plain_mat(&mut mats, Color::srgb(0.45, 0.48, 0.52), 0.8, 0.45);
    let dark = plain_mat(&mut mats, Color::srgb(0.16, 0.17, 0.19), 0.7, 0.5);
    let wood = plain_mat(&mut mats, Color::srgb(0.45, 0.32, 0.20), 0.0, 0.85);
    let red = plain_mat(&mut mats, Color::srgb(0.65, 0.12, 0.12), 0.3, 0.5);
    let cardboard = plain_mat(&mut mats, Color::srgb(0.62, 0.50, 0.34), 0.0, 0.95);
    let yellow = plain_mat(&mut mats, Color::srgb(0.85, 0.70, 0.15), 0.0, 0.8);
    let oil = plain_mat(&mut mats, Color::srgb(0.08, 0.08, 0.09), 0.2, 0.35);
    let glass = mats.add(StandardMaterial { base_color: Color::srgb(0.55, 0.75, 0.95), emissive: Color::srgb(0.55, 0.75, 0.95).to_linear() * 0.6, ..default() });
    let lamp = mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.92, 0.75), emissive: Color::srgb(1.0, 0.92, 0.75).to_linear() * 2.2, ..default() });
    let pad_mat = plain_mat(&mut mats, Color::srgb(0.10, 0.55, 0.65), 0.1, 0.5);
    let pad_rim = mats.add(StandardMaterial { base_color: Color::srgb(0.20, 0.85, 0.95), emissive: Color::srgb(0.20, 0.85, 0.95).to_linear() * 0.9, ..default() });

    let mut obstacles: Vec<(f32, f32, f32, f32)> = Vec::new();
    let obs = |x: f32, z: f32, hx: f32, hz: f32, v: &mut Vec<(f32, f32, f32, f32)>| {
        v.push((x - hx, x + hx, z - hz, z + hz));
    };

    // Floor, ceiling, beams
    box_at(&mut commands, &mut meshes, concrete.clone(), Vec3::new(ROOM_X * 2.0 + 1.0, 0.1, ROOM_Z * 2.0 + 1.0), Vec3::new(0.0, -0.05, 0.0), 0.0);
    box_at(&mut commands, &mut meshes, wall_low.clone(), Vec3::new(ROOM_X * 2.0 + 0.6, 0.2, ROOM_Z * 2.0 + 0.6), Vec3::new(0.0, WALL_H + 0.1, 0.0), 0.0);
    for z in [-4.0_f32, 0.0, 4.0] {
        box_at(&mut commands, &mut meshes, dark.clone(), Vec3::new(ROOM_X * 2.0, 0.22, 0.28), Vec3::new(0.0, WALL_H - 0.12, z), 0.0);
    }

    // Walls (lower band + upper)
    for (pos, size) in [
        (Vec3::new(0.0, 0.5, -ROOM_Z - 0.15), Vec3::new(ROOM_X * 2.0 + 0.6, 1.0, 0.32)),
        (Vec3::new(0.0, 0.5, ROOM_Z + 0.15), Vec3::new(ROOM_X * 2.0 + 0.6, 1.0, 0.32)),
        (Vec3::new(-ROOM_X - 0.15, 0.5, 0.0), Vec3::new(0.32, 1.0, ROOM_Z * 2.0 + 0.6)),
        (Vec3::new(ROOM_X + 0.15, 0.5, 0.0), Vec3::new(0.32, 1.0, ROOM_Z * 2.0 + 0.6)),
    ] { box_at(&mut commands, &mut meshes, wall_low.clone(), size, pos, 0.0); }
    for (pos, size) in [
        (Vec3::new(0.0, WALL_H / 2.0 + 0.5, -ROOM_Z - 0.15), Vec3::new(ROOM_X * 2.0 + 0.6, WALL_H, 0.3)),
        (Vec3::new(0.0, WALL_H / 2.0 + 0.5, ROOM_Z + 0.15), Vec3::new(ROOM_X * 2.0 + 0.6, WALL_H, 0.3)),
        (Vec3::new(-ROOM_X - 0.15, WALL_H / 2.0 + 0.5, 0.0), Vec3::new(0.3, WALL_H, ROOM_Z * 2.0 + 0.6)),
        (Vec3::new(ROOM_X + 0.15, WALL_H / 2.0 + 0.5, 0.0), Vec3::new(0.3, WALL_H, ROOM_Z * 2.0 + 0.6)),
    ] { box_at(&mut commands, &mut meshes, wall.clone(), size, pos, 0.0); }

    // Corner pillars
    for (x, z) in [(-ROOM_X + 0.3, -ROOM_Z + 0.3), (ROOM_X - 0.3, -ROOM_Z + 0.3),
                   (-ROOM_X + 0.3, ROOM_Z - 0.3), (ROOM_X - 0.3, ROOM_Z - 0.3)] {
        box_at(&mut commands, &mut meshes, concrete_dark.clone(), Vec3::new(0.45, WALL_H, 0.45), Vec3::new(x, WALL_H / 2.0, z), 0.0);
        obs(x, z, 0.28, 0.28, &mut obstacles);
    }

    // Floor markings + oil stains
    for x in [-6.0_f32, -3.0, 0.0, 3.0, 6.0] {
        box_at(&mut commands, &mut meshes, yellow.clone(), Vec3::new(0.12, 0.012, 3.2), Vec3::new(x, 0.012, 3.6), 0.0);
    }
    box_at(&mut commands, &mut meshes, steel.clone(), Vec3::new(ROOM_X * 2.0 - 1.0, 0.012, 0.1), Vec3::new(0.0, 0.012, -1.2), 0.0);
    box_at(&mut commands, &mut meshes, steel.clone(), Vec3::new(ROOM_X * 2.0 - 1.0, 0.012, 0.1), Vec3::new(0.0, 0.012, 1.8), 0.0);
    box_at(&mut commands, &mut meshes, oil.clone(), Vec3::new(1.5, 0.014, 1.0), Vec3::new(-3.4, 0.008, 4.3), 0.4);
    box_at(&mut commands, &mut meshes, oil.clone(), Vec3::new(0.9, 0.014, 0.7), Vec3::new(4.8, 0.008, -0.6), -0.3);

    // Sectional garage door (north-west)
    box_at(&mut commands, &mut meshes, steel.clone(), Vec3::new(4.2, WALL_H - 0.4, 0.12), Vec3::new(-4.5, (WALL_H - 0.4) / 2.0, -ROOM_Z + 0.08), 0.0);
    for i in 0..5 {
        box_at(&mut commands, &mut meshes, dark.clone(), Vec3::new(4.2, 0.06, 0.05), Vec3::new(-4.5, 0.35 + i as f32 * 0.58, -ROOM_Z + 0.16), 0.0);
    }
    box_at(&mut commands, &mut meshes, dark.clone(), Vec3::new(0.5, 0.07, 0.08), Vec3::new(-4.5, 1.05, -ROOM_Z + 0.2), 0.0);

    // Personnel door + windows
    box_at(&mut commands, &mut meshes, wood.clone(), Vec3::new(1.0, 2.2, 0.1), Vec3::new(5.5, 1.1, ROOM_Z - 0.06), 0.0);
    for x in [-6.5_f32, -1.0, 4.5] {
        box_at(&mut commands, &mut meshes, glass.clone(), Vec3::new(2.2, 0.9, 0.06), Vec3::new(x, 2.6, ROOM_Z - 0.05), 0.0);
    }
    for x in [1.5_f32, 5.5] {
        box_at(&mut commands, &mut meshes, glass.clone(), Vec3::new(1.8, 0.8, 0.06), Vec3::new(x, 2.7, -ROOM_Z + 0.05), 0.0);
    }

    // Hanging lights + actual lights
    for (x, z) in [(-4.0_f32, 0.0), (0.0, 0.0), (4.0, 0.0), (0.0, -3.5), (0.0, 3.5)] {
        box_at(&mut commands, &mut meshes, dark.clone(), Vec3::new(0.05, 0.5, 0.05), Vec3::new(x, WALL_H - 0.35, z), 0.0);
        box_at(&mut commands, &mut meshes, dark.clone(), Vec3::new(1.1, 0.08, 0.35), Vec3::new(x, WALL_H - 0.62, z), 0.0);
        box_at(&mut commands, &mut meshes, lamp.clone(), Vec3::new(1.0, 0.05, 0.22), Vec3::new(x, WALL_H - 0.68, z), 0.0);
    }
    for (x, z) in [(-4.0_f32, 0.0), (4.0, 0.0), (0.0, -3.5)] {
        commands.spawn((
            PointLight { intensity: 60.0, color: Color::srgb(1.0, 0.93, 0.8), range: 11.0, ..default() },
            Transform::from_xyz(x, WALL_H - 0.85, z),
        ));
    }
    commands.spawn((
        DirectionalLight { illuminance: 0.7, color: Color::srgb(0.8, 0.9, 1.0), ..default() },
        Transform::from_rotation(Quat::from_euler(EulerRot::XYZ, -0.9, 0.4, 0.0)),
    ));

    // Workbench + tool cabinet (west)
    box_at(&mut commands, &mut meshes, wood.clone(), Vec3::new(0.7, 0.08, 2.6), Vec3::new(-ROOM_X + 0.45, 0.92, 1.6), 0.0);
    box_at(&mut commands, &mut meshes, red.clone(), Vec3::new(0.55, 1.1, 0.8), Vec3::new(-ROOM_X + 0.4, 0.55, 3.4), 0.0);
    obs(-ROOM_X + 0.45, 1.6, 0.42, 1.35, &mut obstacles);
    obs(-ROOM_X + 0.4, 3.4, 0.35, 0.45, &mut obstacles);

    // Shelving + boxes (east)
    for z in [-1.5_f32, 0.5] {
        for lvl in 0..3 {
            box_at(&mut commands, &mut meshes, steel.clone(), Vec3::new(0.5, 0.06, 1.9), Vec3::new(ROOM_X - 0.35, 0.55 + lvl as f32 * 0.62, z), 0.0);
            for dx in [-0.6_f32, 0.15, 0.85] {
                box_at(&mut commands, &mut meshes, cardboard.clone(), Vec3::new(0.42, 0.4, 0.55), Vec3::new(ROOM_X - 0.35, 0.78 + lvl as f32 * 0.62, z + dx), 0.0);
            }
        }
        obs(ROOM_X - 0.35, z, 0.3, 1.0, &mut obstacles);
    }

    // Crates, barrels, tires (decor + obstacles)
    box_at(&mut commands, &mut meshes, cardboard.clone(), Vec3::new(0.8, 0.8, 0.8), Vec3::new(-ROOM_X + 0.7, 0.4, -3.6), 0.2);
    box_at(&mut commands, &mut meshes, cardboard.clone(), Vec3::new(0.8, 0.8, 0.8), Vec3::new(-ROOM_X + 0.72, 1.2, -3.55), -0.15);
    box_at(&mut commands, &mut meshes, wood.clone(), Vec3::new(0.65, 0.65, 0.65), Vec3::new(-ROOM_X + 1.6, 0.33, -3.5), 0.5);
    obs(-ROOM_X + 0.7, -3.6, 0.55, 0.55, &mut obstacles);
    box_at(&mut commands, &mut meshes, red.clone(), Vec3::new(0.62, 0.92, 0.62), Vec3::new(ROOM_X - 0.65, 0.46, 4.6), 0.0);
    box_at(&mut commands, &mut meshes, steel.clone(), Vec3::new(0.58, 0.95, 0.58), Vec3::new(ROOM_X - 1.5, 0.48, 4.8), 0.3);
    obs(ROOM_X - 0.65, 4.6, 0.4, 0.4, &mut obstacles);
    obs(ROOM_X - 1.5, 4.8, 0.38, 0.38, &mut obstacles);
    for i in 0..3 {
        box_at(&mut commands, &mut meshes, dark.clone(), Vec3::new(0.72, 0.26, 0.72), Vec3::new(-ROOM_X + 0.65, 0.14 + i as f32 * 0.27, ROOM_Z - 0.7), i as f32 * 0.3);
    }
    obs(-ROOM_X + 0.65, ROOM_Z - 0.7, 0.42, 0.42, &mut obstacles);

    // Cable tray
    box_at(&mut commands, &mut meshes, dark.clone(), Vec3::new(ROOM_X * 2.0 - 1.0, 0.08, 0.3), Vec3::new(0.0, WALL_H - 0.45, -ROOM_Z + 0.7), 0.0);

    // Breaker panel (north wall) — interactive
    let panel_mesh = meshes.add(Cuboid::new(0.95, 1.25, 0.22));
    commands.spawn((
        Mesh3d(panel_mesh), MeshMaterial3d(steel.clone()),
        Transform::from_xyz(2.0, 1.6, -ROOM_Z + 0.16),
        BreakerPanel,
    ));
    box_at(&mut commands, &mut meshes, dark.clone(), Vec3::new(0.8, 1.05, 0.05), Vec3::new(2.0, 1.6, -ROOM_Z + 0.29), 0.0);
    box_at(&mut commands, &mut meshes, lamp.clone(), Vec3::new(0.12, 0.12, 0.04), Vec3::new(1.72, 2.02, -ROOM_Z + 0.33), 0.0);
    for i in 0..6 {
        let m = if i < 2 { lamp.clone() } else { dark.clone() };
        box_at(&mut commands, &mut meshes, m, Vec3::new(0.09, 0.16, 0.05), Vec3::new(1.78 + (i % 3) as f32 * 0.22, 1.85 - (i / 3) as f32 * 0.35, -ROOM_Z + 0.32), 0.0);
    }
    obs(2.0, -ROOM_Z + 0.3, 0.55, 0.3, &mut obstacles);

    // Purchase pads
    let pads: [(PadKind, Vec3); 8] = [
        (PadKind::Rack, Vec3::new(-4.5, 0.03, -4.3)),
        (PadKind::Rack, Vec3::new(-1.5, 0.03, -4.3)),
        (PadKind::Rack, Vec3::new(1.5, 0.03, -4.3)),
        (PadKind::Rack, Vec3::new(4.5, 0.03, -4.3)),
        (PadKind::Blade, Vec3::new(-6.9, 0.03, -1.2)),
        (PadKind::Storage, Vec3::new(6.9, 0.03, -1.2)),
        (PadKind::Gpu, Vec3::new(6.9, 0.03, 1.6)),
        (PadKind::Power, Vec3::new(3.9, 0.03, -5.0)),
    ];
    for (kind, pos) in pads {
        box_at(&mut commands, &mut meshes, pad_rim.clone(), Vec3::new(1.62, 0.03, 1.22), pos - Vec3::Y * 0.015, 0.0);
        let mesh = meshes.add(Cuboid::new(1.5, 0.06, 1.1));
        commands.spawn((
            Mesh3d(mesh), MeshMaterial3d(pad_mat.clone()),
            Transform::from_xyz(pos.x, pos.y, pos.z),
            PurchasePad { kind },
        ));
    }

    // Ghost preview (transparent, moved at runtime)
    let ghost_mat = mats.add(StandardMaterial {
        base_color: Color::srgba(0.3, 0.9, 0.4, 0.35),
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    let ghost_mesh = meshes.add(Cuboid::new(0.85, 2.0, 0.75));
    commands.spawn((
        Mesh3d(ghost_mesh), MeshMaterial3d(ghost_mat),
        Transform::from_xyz(0.0, -10.0, 0.0),
        GhostPreview,
    ));

    world_state.obstacles = obstacles;
}

fn setup_camera(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 1.7, 4.8),
        Player,
    ));
}

// ---------------------------------------------------------------------------
// UI helpers + menus
// ---------------------------------------------------------------------------

fn ui_text(s: &str, size: f32, color: Color) -> impl Bundle {
    (Text::new(s.to_string()), TextFont { font_size: size, ..default() }, TextColor(color))
}

fn panel_node() -> Node {
    Node {
        width: Val::Percent(100.0), height: Val::Percent(100.0),
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        row_gap: Val::Px(14.0),
        ..default()
    }
}

fn menu_button(parent: &mut ChildSpawnerCommands, label: &str, id: &'static str) {
    parent.spawn((
        Button,
        Node {
            width: Val::Px(320.0), height: Val::Px(56.0),
            justify_content: JustifyContent::Center, align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(2.0)), ..default()
        },
        BorderColor(Color::srgb(0.35, 0.75, 0.9)),
        BackgroundColor(Color::srgb(0.10, 0.16, 0.24)),
        MenuButtonId(id),
    )).with_children(|p| { p.spawn(ui_text(label, 22.0, Color::srgb(0.9, 0.96, 1.0))); });
}

fn spawn_main_menu(mut commands: Commands, version: Res<GameVersion>) {
    let ver = format_version(&version.0);
    commands.spawn((
        Node { position_type: PositionType::Absolute, left: Val::Px(0.0), top: Val::Px(0.0), right: Val::Px(0.0), bottom: Val::Px(0.0), ..default() },
        BackgroundColor(Color::srgba(0.03, 0.05, 0.09, 0.78)),
        MenuRoot,
    )).with_children(|parent| {
        parent.spawn(panel_node()).with_children(|p| {
            p.spawn(ui_text("DATACENTER TYCOON", 52.0, Color::srgb(0.95, 0.98, 1.0)));
            p.spawn(ui_text("Turn a garage into a money-printing server farm.", 18.0, Color::srgb(0.65, 0.8, 0.95)));
            p.spawn((ui_text(&ver, 20.0, Color::srgb(1.0, 0.85, 0.4)), VersionLabel));
            menu_button(p, "▶  Play", "play");
            p.spawn(ui_text(
                "WASD move · Shift sprint · Mouse look · E interact / buy · Click place · R rotate · F toggle rack power · P pause",
                14.0, Color::srgb(0.55, 0.65, 0.8)));
            p.spawn(ui_text(
                "Buy a rack at a cyan floor pad, add hardware, connect power at the breaker panel, and earn $ every second.",
                14.0, Color::srgb(0.55, 0.65, 0.8)));
        });
    });
}

fn clear_main_menu(mut commands: Commands, q: Query<Entity, With<MenuRoot>>) {
    for e in &q { commands.entity(e).despawn(); }
}

fn main_menu_buttons(
    mut next: ResMut<NextState<GameState>>,
    q: Query<(&Interaction, &MenuButtonId), Changed<Interaction>>,
) {
    for (interaction, id) in &q {
        if *interaction == Interaction::Pressed && id.0 == "play" {
            next.set(GameState::Playing);
        }
    }
}

fn pause_buttons(
    mut next: ResMut<NextState<GameState>>,
    q: Query<(&Interaction, &MenuButtonId), Changed<Interaction>>,
) {
    for (interaction, id) in &q {
        if *interaction != Interaction::Pressed { continue; }
        match id.0 {
            "resume" => next.set(GameState::Playing),
            "quit" => next.set(GameState::MainMenu),
            _ => {}
        }
    }
}

fn unlock_cursor(windows: &mut Query<&mut Window, With<PrimaryWindow>>) {
    if let Ok(mut w) = windows.single_mut() {
        w.cursor_options.grab_mode = CursorGrabMode::None;
        w.cursor_options.visible = true;
    }
}

fn enter_playing(
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut build: ResMut<BuildState>,
) {
    build.placing = None;
    if let Ok(mut w) = windows.single_mut() {
        w.cursor_options.grab_mode = CursorGrabMode::Locked;
        w.cursor_options.visible = false;
    }
    info!("DataCenter Tycoon: playing");
}

fn pause_enter(
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut commands: Commands,
    version: Res<GameVersion>,
    econ: Res<Economy>,
) {
    unlock_cursor(&mut windows);
    let ver = format_version(&version.0);
    let stats = format!("Money ${:.0} · Earned ${:.0} · Breaker capacity {:.0} kW",
        econ.money, econ.total_earned, econ.capacity_kw);
    commands.spawn((
        Node { position_type: PositionType::Absolute, left: Val::Px(0.0), top: Val::Px(0.0), right: Val::Px(0.0), bottom: Val::Px(0.0), ..default() },
        BackgroundColor(Color::srgba(0.03, 0.05, 0.09, 0.82)),
        PauseRoot,
    )).with_children(|parent| {
        parent.spawn(panel_node()).with_children(|p| {
            p.spawn(ui_text("PAUSED", 44.0, Color::srgb(0.95, 0.98, 1.0)));
            p.spawn((ui_text(&ver, 20.0, Color::srgb(1.0, 0.85, 0.4)), VersionLabel));
            p.spawn(ui_text(&stats, 18.0, Color::srgb(0.8, 0.9, 1.0)));
            menu_button(p, "▶  Resume", "resume");
            menu_button(p, "Back to Main Menu", "quit");
        });
    });
}

fn pause_exit(mut commands: Commands, q: Query<Entity, With<PauseRoot>>) {
    for e in &q { commands.entity(e).despawn(); }
}

/// P / Esc: pause from Playing; resume from Paused (P only, Esc in a browser
/// is consumed by pointer-lock exit). Esc while placing cancels placement.
fn escape_key(
    keys: Res<ButtonInput<KeyCode>>,
    mut next: ResMut<NextState<GameState>>,
    state: Res<State<GameState>>,
    mut build: ResMut<BuildState>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    match state.get() {
        GameState::Playing => {
            if keys.just_pressed(KeyCode::Escape) && build.placing.is_some() {
                build.placing = None;
                return;
            }
            if keys.just_pressed(KeyCode::KeyP) || keys.just_pressed(KeyCode::Escape) {
                unlock_cursor(&mut windows);
                next.set(GameState::Paused);
            }
        }
        GameState::Paused => {
            if keys.just_pressed(KeyCode::KeyP) {
                next.set(GameState::Playing);
            }
        }
        GameState::MainMenu => {}
    }
}

// ---------------------------------------------------------------------------
// HUD + touch controls
// ---------------------------------------------------------------------------

fn spawn_hud(mut commands: Commands, econ: Res<Economy>) {
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(10.0), top: Val::Px(10.0), right: Val::Px(10.0), bottom: Val::Px(10.0),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::SpaceBetween,
            ..default()
        },
        GlobalZIndex(5),
        HudRoot,
    )).with_children(|parent| {
        parent.spawn(Node {
            width: Val::Percent(100.0), flex_direction: FlexDirection::Row,
            justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::FlexStart,
            ..default()
        }).with_children(|p| {
            p.spawn((
                Node { padding: UiRect::all(Val::Px(10.0)), flex_direction: FlexDirection::Column, ..default() },
                BackgroundColor(Color::srgba(0.04, 0.07, 0.12, 0.72)),
            )).with_children(|c| {
                c.spawn((ui_text(&format!("$ ${:.0}", econ.money), 26.0, Color::srgb(1.0, 0.88, 0.45)), HudMoney));
                c.spawn((ui_text("Income $0/s · Power 0.00/2 kW", 15.0, Color::srgb(0.8, 0.9, 1.0)), HudStats));
            });
            p.spawn((
                Node { padding: UiRect::all(Val::Px(8.0)), ..default() },
                BackgroundColor(Color::srgba(0.04, 0.07, 0.12, 0.55)),
            )).with_children(|c| {
                c.spawn(ui_text("P pause · E interact · Click place · R rotate · F rack power", 13.0, Color::srgb(0.7, 0.82, 0.95)));
            });
        });
        parent.spawn(Node {
            width: Val::Percent(100.0), align_items: AlignItems::Center,
            justify_content: JustifyContent::Center, ..default()
        }).with_children(|p| {
            p.spawn((
                Node { padding: UiRect { left: Val::Px(14.0), right: Val::Px(14.0), top: Val::Px(8.0), bottom: Val::Px(8.0) }, ..default() },
                BackgroundColor(Color::srgba(0.04, 0.07, 0.12, 0.72)),
            )).with_children(|c| {
                c.spawn((ui_text("", 18.0, Color::srgb(0.95, 0.98, 1.0)), HudPrompt));
            });
        });
    });

    // Touch D-pad (bottom-left) + invisible TouchMove state holder.
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(14.0), bottom: Val::Px(76.0),
            width: Val::Px(132.0), height: Val::Px(132.0),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::SpaceBetween,
            ..default()
        },
        GlobalZIndex(6),
        TouchRoot,
    )).with_children(|parent| {
        parent.spawn(Node { width: Val::Percent(100.0), justify_content: JustifyContent::Center, ..default() })
            .with_children(|p| { touch_btn(p, "^", Vec2::new(0.0, 1.0)); });
        parent.spawn(Node { width: Val::Percent(100.0), justify_content: JustifyContent::SpaceBetween, ..default() })
            .with_children(|p| {
                touch_btn(p, "<", Vec2::new(-1.0, 0.0));
                touch_btn(p, "v", Vec2::new(0.0, -1.0));
                touch_btn(p, ">", Vec2::new(1.0, 0.0));
            });
    });
    commands.spawn((TouchMove(Vec2::ZERO), Visibility::Hidden));
}

fn touch_btn(parent: &mut ChildSpawnerCommands, label: &str, dir: Vec2) {
    parent.spawn((
        Button,
        Node { width: Val::Px(42.0), height: Val::Px(42.0),
               justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
        BackgroundColor(Color::srgba(0.12, 0.2, 0.3, 0.65)),
        TouchDir(dir),
    )).with_children(|p| { p.spawn(ui_text(label, 18.0, Color::WHITE)); });
}

fn despawn_hud(
    mut commands: Commands,
    roots: Query<Entity, Or<(With<HudRoot>, With<TouchRoot>, With<TouchMove>)>>,
) {
    for e in &roots { commands.entity(e).despawn(); }
}

fn touch_buttons(
    q: Query<(&Interaction, &TouchDir), Changed<Interaction>>,
    mut tm: Query<&mut TouchMove>,
) {
    let mut active = Vec2::ZERO;
    for (interaction, dir) in &q {
        if *interaction == Interaction::Pressed { active = dir.0; }
    }
    if let Ok(mut t) = tm.single_mut() { t.0 = active; }
}

fn update_hud(
    econ: Res<Economy>,
    mut money_q: Query<&mut Text, (With<HudMoney>, Without<HudStats>)>,
    mut stats_q: Query<&mut Text, (With<HudStats>, Without<HudMoney>)>,
    racks_q: Query<&Rack>,
) {
    let used: f64 = racks_q.iter().filter(|r| r.powered)
        .flat_map(|r| r.slots.iter().flatten())
        .map(|h| h.draw_kw()).sum();
    if let Ok(mut t) = money_q.single_mut() { **t = format!("$ ${:.0}", econ.money); }
    if let Ok(mut t) = stats_q.single_mut() {
        **t = format!("Income ${:.2}/s · Electricity -${:.2}/s · Power {:.2}/{:.0} kW · Earned ${:.0}",
            econ.last_income, econ.last_elec_cost, used, econ.capacity_kw, econ.total_earned);
    }
}

// ---------------------------------------------------------------------------
// Player look & move
// ---------------------------------------------------------------------------

/// Camera yaw/pitch live in a resource (not a component) so look/move/
/// targeting/ghost systems can all read/write Transform without B0001
/// query-conflict panics when they run in any combination.
#[derive(Resource, Default)]
struct PlayerLook { yaw: f32, pitch: f32 }

fn player_look(
    mut motion: EventReader<MouseMotion>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut look: ResMut<PlayerLook>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    let locked = windows.single().is_ok_and(|w| w.cursor_options.grab_mode == CursorGrabMode::Locked);
    let mut delta = Vec2::ZERO;
    for e in motion.read() { delta += e.delta; }
    if delta == Vec2::ZERO { return; }
    if !locked && !buttons.pressed(MouseButton::Left) { return; } // drag fallback
    let sens = 0.0022;
    look.yaw -= delta.x * sens;
    look.pitch = (look.pitch - delta.y * sens).clamp(-1.45, 1.45);
}

fn apply_look(look: Res<PlayerLook>, mut q: Query<&mut Transform, With<Camera3d>>) {
    if let Ok(mut tf) = q.single_mut() {
        tf.rotation = Quat::from_euler(EulerRot::YXZ, look.yaw, look.pitch, 0.0);
    }
}

fn player_move(
    time: Res<Time>, keys: Res<ButtonInput<KeyCode>>,
    touch: Query<&TouchMove>,
    mut q: Query<&mut Transform, With<Player>>,
    world: Res<WorldState>,
    look: Res<PlayerLook>,
) {
    let Ok(mut tf) = q.single_mut() else { return };
    let dt = time.delta_secs().min(0.05);
    let sprint = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let speed = if sprint { SPRINT_SPEED } else { PLAYER_SPEED };

    let mut input = Vec2::ZERO;
    if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) { input.y += 1.0; }
    if keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown) { input.y -= 1.0; }
    if keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft) { input.x -= 1.0; }
    if keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight) { input.x += 1.0; }
    if let Ok(t) = touch.single() { input += t.0; }
    if input.length_squared() > 1.0 { input = input.normalize(); }

    let fwd = Quat::from_rotation_y(look.yaw) * Vec3::NEG_Z;
    let right = Quat::from_rotation_y(look.yaw) * Vec3::X;
    let wish = (fwd * input.y + right * input.x).normalize_or_zero();
    tf.translation += wish * speed * dt;

    tf.translation.x = tf.translation.x.clamp(-ROOM_X + PLAYER_R + 0.05, ROOM_X - PLAYER_R - 0.05);
    tf.translation.z = tf.translation.z.clamp(-ROOM_Z + PLAYER_R + 0.05, ROOM_Z - PLAYER_R - 0.05);
    tf.translation.y = 1.7;

    let mut obstacles = world.obstacles.clone();
    for (rx, rz) in &world.rack_positions {
        obstacles.push((rx - 0.55, rx + 0.55, rz - 0.5, rz + 0.5));
    }
    let p = tf.translation;
    for (minx, maxx, minz, maxz) in obstacles {
        let cx = p.x.clamp(minx, maxx);
        let cz = p.z.clamp(minz, maxz);
        let dx = p.x - cx; let dz = p.z - cz;
        let d2 = dx * dx + dz * dz;
        if d2 < PLAYER_R * PLAYER_R {
            if d2 > 1e-6 {
                let d = d2.sqrt();
                tf.translation.x = cx + dx / d * PLAYER_R;
                tf.translation.z = cz + dz / d * PLAYER_R;
            } else {
                let pens = [p.x - minx, maxx - p.x, p.z - minz, maxz - p.z];
                let idx = pens.iter().enumerate()
                    .min_by(|a, b| a.1.partial_cmp(b.1).unwrap()).unwrap().0;
                match idx {
                    0 => tf.translation.x = minx - PLAYER_R,
                    1 => tf.translation.x = maxx + PLAYER_R,
                    2 => tf.translation.z = minz - PLAYER_R,
                    _ => tf.translation.z = maxz + PLAYER_R,
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Targeting
// ---------------------------------------------------------------------------

fn facing_dot(player_pos: Vec3, yaw: f32, target: Vec3) -> f32 {
    let fwd = Quat::from_rotation_y(yaw) * Vec3::NEG_Z;
    let to = (target - player_pos).with_y(0.0);
    if to.length_squared() < 1e-6 { return 1.0; }
    fwd.normalize().dot(to.normalize())
}

fn targeting(
    world_snap: Res<WorldState>,
    pads: Query<(Entity, &Transform, &PurchasePad)>,
    racks: Query<(Entity, &Transform, &Rack)>,
    breaker: Query<(Entity, &Transform), With<BreakerPanel>>,
    mut build: ResMut<BuildState>,
    mut prompt_q: Query<&mut Text, (With<HudPrompt>, Without<HudMoney>, Without<HudStats>)>,
    econ: Res<Economy>,
    look: Res<PlayerLook>,
) {
    let pos = world_snap.player_pos;
    build.target_pad = None;
    build.target_rack = None;
    build.target_breaker = false;
    let mut best_score = 0.55f32;
    let mut best_prompt = String::new();

    for (_e, ptf, pad) in &pads {
        let d = pos.distance(ptf.translation);
        if d < 3.2 {
            let score = facing_dot(pos, look.yaw, ptf.translation);
            if score > best_score || d < 1.2 {
                best_score = score.max(best_score);
                build.target_pad = Some(pad.kind);
                best_prompt = format!("[E] {} · ${:.0}", pad.kind.label(), pad.kind.cost_label(&econ));
            }
        }
    }
    for (e, rtf, rack) in &racks {
        let d = pos.distance(rtf.translation);
        if d < 3.6 {
            let score = facing_dot(pos, look.yaw, rtf.translation);
            if score > best_score || d < 1.3 {
                best_score = score.max(best_score);
                build.target_rack = Some(e);
                let free = rack.slots.iter().filter(|s| s.is_none()).count();
                let hw: f64 = rack.slots.iter().flatten().map(|h| h.income()).sum();
                best_prompt = format!(
                    "[E/F] Rack #{} · {} free slot(s) · ${:.1}/s installed · power {} — [F] toggle, install at hardware pads",
                    rack.id, free, hw, if rack.powered { "ON" } else { "OFF" });
                build.target_pad = None;
            }
        }
    }
    for (_e, btf) in &breaker {
        let d = pos.distance(btf.translation);
        if d < 3.4 && facing_dot(pos, look.yaw, btf.translation) > 0.4 {
            build.target_breaker = true;
            build.target_pad = None;
            build.target_rack = None;
            best_prompt = format!("[E] Breaker Panel · capacity {:.0} kW · upgrade ${:.0} (+2 kW)",
                econ.capacity_kw, econ.power_cost());
        }
    }

    if let Some(place) = build.placing {
        best_prompt = if build.ghost_valid {
            format!("Click to place · R rotate · Right-click / Esc cancel ({}).",
                match place {
                    PlaceKind::Rack => format!("Rack ${:.0}", RACK_COST),
                    PlaceKind::Hardware(h) => format!("{} ${:.0} into targeted rack", h.name(), h.cost()),
                })
        } else {
            "Can't place here — move to a clear spot inside the garage / face a rack with a free slot. Right-click cancel.".to_string()
        };
    }

    if let Ok(mut t) = prompt_q.single_mut() { **t = best_prompt; }
}

// ---------------------------------------------------------------------------
// Placement ghost, racks, hardware
// ---------------------------------------------------------------------------

fn ghost_update(
    mut build: ResMut<BuildState>,
    keys: Res<ButtonInput<KeyCode>>,
    mut ghost_q: Query<(&mut Transform, &mut MeshMaterial3d<StandardMaterial>), With<GhostPreview>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    world: Res<WorldState>,
    look: Res<PlayerLook>,
) {
    if keys.just_pressed(KeyCode::KeyR) && build.placing.is_some() {
        build.ghost_yaw += std::f32::consts::FRAC_PI_2;
    }
    let Ok((mut gtf, mut gmat)) = ghost_q.single_mut() else { return };
    let Some(place) = build.placing else {
        gtf.translation = Vec3::new(0.0, -10.0, 0.0);
        build.ghost_valid = false;
        return;
    };
    let fwd = Quat::from_rotation_y(look.yaw) * Vec3::NEG_Z;
    let mut spot = world.player_pos + fwd * 2.0;
    spot.x = (spot.x * 2.0).round() / 2.0;
    spot.z = (spot.z * 2.0).round() / 2.0;

    let valid = match place {
        PlaceKind::Rack => {
            spot.x.abs() < ROOM_X - 0.8 && spot.z.abs() < ROOM_Z - 0.8
                && !world.rack_positions.iter().any(|(rx, rz)| {
                    (rx - spot.x).abs() < 1.3 && (rz - spot.z).abs() < 1.2 })
                && !world.obstacles.iter().any(|(a, b, c, d)| {
                    spot.x > *a - 1.0 && spot.x < *b + 1.0 && spot.z > *c - 1.0 && spot.z < *d + 1.0 })
        }
        PlaceKind::Hardware(_) => build.target_rack.is_some(),
    };
    build.ghost_valid = valid;
    build.ghost_pos = spot;

    let (scale, ghost_pos) = match place {
        PlaceKind::Rack => (Vec3::ONE, Vec3::new(spot.x, 1.0, spot.z)),
        PlaceKind::Hardware(_) => (Vec3::new(0.7, 0.12, 0.6), spot.with_y(1.7)),
    };
    gtf.translation = ghost_pos;
    gtf.rotation = Quat::from_rotation_y(build.ghost_yaw);
    gtf.scale = scale;
    if let Some(m) = mats.get_mut(&mut gmat.0) {
        m.base_color = if valid { Color::srgba(0.3, 0.9, 0.4, 0.35) } else { Color::srgba(0.95, 0.3, 0.3, 0.35) };
    }
}

fn spawn_rack(
    commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>,
    pos: Vec3, yaw: f32, id: u32, world: &WorldState,
) -> Entity {
    let body_mat = plain_mat(mats, Color::srgb(0.16, 0.18, 0.22), 0.6, 0.45);
    let frame_mat = plain_mat(mats, Color::srgb(0.32, 0.35, 0.4), 0.7, 0.4);
    let body = meshes.add(Cuboid::new(0.85, 2.0, 0.75));
    let led = led_mat(mats, Color::srgb(0.45, 0.1, 0.1));
    let entity = commands.spawn((
        Mesh3d(body), MeshMaterial3d(body_mat),
        Transform::from_xyz(pos.x, 1.0, pos.z).with_rotation(Quat::from_rotation_y(yaw)),
        Rack { id, slots: [None; RACK_SLOTS], manually_on: true, powered: false },
    )).id();

    let rail = meshes.add(Cuboid::new(0.06, 1.8, 0.05));
    let unit_mesh = meshes.add(Cuboid::new(0.68, 0.2, 0.05));
    let led_mesh = meshes.add(Cuboid::new(0.07, 0.07, 0.04));
    for sx in [-0.4_f32, 0.4] {
        commands.spawn((
            Mesh3d(rail.clone()), MeshMaterial3d(frame_mat.clone()),
            Transform::from_xyz(sx, 0.0, 0.39),
            ChildOf(entity),
        ));
    }
    for i in 0..RACK_SLOTS {
        let y = -0.78 + i as f32 * 0.31;
        commands.spawn((
            Mesh3d(unit_mesh.clone()), MeshMaterial3d(frame_mat.clone()),
            Transform::from_xyz(0.0, y, 0.39),
            ChildOf(entity),
        ));
    }
    commands.spawn((
        Mesh3d(led_mesh), MeshMaterial3d(led),
        Transform::from_xyz(0.32, 0.9, 0.4),
        ChildOf(entity),
        RackLed(id),
    ));
    cable_for_rack(commands, meshes, mats, world, pos);
    entity
}

fn install_hardware(
    commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>,
    rack_entity: Entity, slot: usize, kind: HardwareKind,
) {
    let size = kind.size();
    let mesh = meshes.add(Cuboid::new(size.x, size.y, size.z + 0.08));
    let mat = plain_mat(mats, kind.color(), 0.5, 0.45);
    let y = -0.78 + slot as f32 * 0.31;
    commands.spawn((
        Mesh3d(mesh), MeshMaterial3d(mat),
        Transform::from_xyz(0.0, y, 0.05),
        ChildOf(rack_entity),
    ));
}

fn buy_power_upgrade(econ: &mut Economy) {
    let cost = econ.power_cost();
    if econ.money < cost { warn!("Need ${cost:.0} to upgrade breaker"); return; }
    econ.money -= cost;
    econ.power_level += 1;
    econ.capacity_kw += 2.0;
    info!("Breaker upgraded: capacity now {:.0} kW", econ.capacity_kw);
}

fn confirm_action(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut econ: ResMut<Economy>,
    mut build: ResMut<BuildState>,
    world: Res<WorldState>,
    mut racks: Query<(Entity, &mut Rack)>,
) {
    let clicked = mouse.just_pressed(MouseButton::Left);
    let e_pressed = keys.just_pressed(KeyCode::KeyE);
    if !clicked && !e_pressed { return; }

    if mouse.just_pressed(MouseButton::Right) {
        build.placing = None;
    }

    // Placing: Left click (or E) confirms.
    if let Some(place) = build.placing {
        if !build.ghost_valid { return; }
        match place {
            PlaceKind::Rack => {
                if econ.money < RACK_COST { warn!("Not enough money for a rack"); return; }
                econ.money -= RACK_COST;
                build.next_rack_id += 1;
                let id = build.next_rack_id;
                let pos = build.ghost_pos;
                let yaw = build.ghost_yaw;
                spawn_rack(&mut commands, &mut meshes, &mut mats, pos, yaw, id, &world);
                info!("Bought rack #{id} for ${RACK_COST:.0} at ({:.1}, {:.1})", pos.x, pos.z);
                build.placing = None;
            }
            PlaceKind::Hardware(kind) => {
                if let Some(re) = build.target_rack {
                    if let Ok((_e, mut rack)) = racks.get_mut(re) {
                        if let Some(slot) = rack.slots.iter().position(|s| s.is_none()) {
                            if econ.money < kind.cost() { warn!("Not enough money"); return; }
                            econ.money -= kind.cost();
                            rack.slots[slot] = Some(kind);
                            let rack_id = rack.id;
                            drop(rack);
                            install_hardware(&mut commands, &mut meshes, &mut mats, re, slot, kind);
                            info!("Installed {} into rack #{} slot {}", kind.name(), rack_id, slot);
                            build.placing = None;
                        }
                    }
                }
            }
        }
        return;
    }

    // Not placing: E interacts.
    if !e_pressed { return; }
    match build.target_pad {
        Some(PadKind::Rack) => {
            if econ.money < RACK_COST { warn!("Need ${RACK_COST:.0} for a rack"); return; }
            build.placing = Some(PlaceKind::Rack);
            build.ghost_yaw = 0.0;
            info!("Placing rack — click to confirm (${RACK_COST:.0})");
        }
        Some(PadKind::Blade) => { build.placing = Some(PlaceKind::Hardware(HardwareKind::Blade)); build.ghost_yaw = 0.0; }
        Some(PadKind::Storage) => { build.placing = Some(PlaceKind::Hardware(HardwareKind::Storage)); build.ghost_yaw = 0.0; }
        Some(PadKind::Gpu) => { build.placing = Some(PlaceKind::Hardware(HardwareKind::Gpu)); build.ghost_yaw = 0.0; }
        Some(PadKind::Power) => buy_power_upgrade(&mut econ),
        None => {
            if build.target_breaker {
                buy_power_upgrade(&mut econ);
            } else if build.target_rack.is_some() {
                info!("Face a hardware pad, press E, then face a rack and click to install.");
            }
        }
    }
}

fn toggle_rack_power(
    keys: Res<ButtonInput<KeyCode>>,
    build: Res<BuildState>,
    mut racks: Query<&mut Rack>,
) {
    if !keys.just_pressed(KeyCode::KeyF) { return; }
    if let Some(re) = build.target_rack {
        if let Ok(mut rack) = racks.get_mut(re) {
            rack.manually_on = !rack.manually_on;
            info!("Rack #{} manually {}", rack.id, if rack.manually_on { "ON" } else { "OFF" });
        }
    }
}

// ---------------------------------------------------------------------------
// Economy tick (1/sec): distribute breaker capacity, income − electricity
// ---------------------------------------------------------------------------

fn economy_tick(
    time: Res<Time>,
    mut econ: ResMut<Economy>,
    mut racks: Query<(Entity, &mut Rack)>,
    led_q: Query<(&MeshMaterial3d<StandardMaterial>, &RackLed)>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    econ.tick_accum += time.delta_secs() as f64;
    if econ.tick_accum < 1.0 { return; }
    econ.tick_accum %= 1.0;

    let mut order: Vec<(u32, Entity)> = racks.iter().map(|(e, r)| (r.id, e)).collect();
    order.sort();
    let mut used = 0.0f64;
    let mut powered_map: HashMap<Entity, bool> = HashMap::new();
    for (_id, e) in order {
        let Ok((_e2, rack)) = racks.get(e) else { continue };
        let draw: f64 = rack.slots.iter().flatten().map(|h| h.draw_kw()).sum();
        let on = rack.manually_on && used + draw <= econ.capacity_kw + 1e-9;
        if on { used += draw; }
        powered_map.insert(e, on);
    }
    let mut income = 0.0f64;
    let mut draw_total = 0.0f64;
    for (e, mut rack) in &mut racks {
        rack.powered = powered_map.get(&e).copied().unwrap_or(false);
        if rack.powered {
            income += rack.slots.iter().flatten().map(|h| h.income()).sum::<f64>();
            draw_total += rack.slots.iter().flatten().map(|h| h.draw_kw()).sum::<f64>();
        }
    }
    let elec_cost = draw_total * ELEC_PER_KW_SEC;
    econ.money += income - elec_cost;
    econ.total_earned += income.max(0.0);
    econ.last_income = income;
    econ.last_elec_cost = elec_cost;

    // LEDs: green powered, amber installed-but-off, dim red empty.
    let by_id: HashMap<u32, (bool, bool)> = racks.iter()
        .map(|(_e, r)| (r.id, (r.powered, r.slots.iter().any(|s| s.is_some())))).collect();
    for (led_mat, led) in &led_q {
        let (on, hw) = by_id.get(&led.0).copied().unwrap_or((false, false));
        let c = if on { Color::srgb(0.2, 0.95, 0.3) } else if hw { Color::srgb(0.9, 0.5, 0.1) } else { Color::srgb(0.45, 0.1, 0.1) };
        if let Some(m) = mats.get_mut(&led_mat.0) {
            m.base_color = c;
            m.emissive = c.to_linear() * 2.2;
        }
    }
}

// ---------------------------------------------------------------------------
// QA hooks (headless / ?autotest=1) — harmless in normal play
// ---------------------------------------------------------------------------

fn mark_ready(
    time: Res<Time>,
    econ: Res<Economy>,
    racks: Query<&Rack>,
    mut timer: Local<f32>,
) {
    *timer += time.delta_secs();
    #[cfg(target_arch = "wasm32")]
    if *timer > 0.5 {
        *timer = 0.0;
        let n_racks = racks.iter().count();
        let n_hw: usize = racks.iter().map(|r| r.slots.iter().filter(|s| s.is_some()).count()).sum();
        let n_powered = racks.iter().filter(|r| r.powered).count();
        let js = format!(
            "window.__gameReady=true; window.__testState={{money:{:.2},income:{:.2},elec:{:.2},racks:{},hardware:{},powered:{},capacityKw:{:.2},earned:{:.2}}};",
            econ.money, econ.last_income, econ.last_elec_cost, n_racks, n_hw, n_powered,
            econ.capacity_kw, econ.total_earned);
        let _ = js_sys::eval(&js);
    }
}

/// With `?autotest=1`, exercise the full loop: buy+place a rack, install a
/// blade, ensure power, wait for income ticks, then signal completion.
fn autotest_driver(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    #[allow(unused_mut)] mut econ: ResMut<Economy>,
    #[allow(unused_mut)] mut build: ResMut<BuildState>,
    #[allow(unused_mut)] mut world: ResMut<WorldState>,
    #[cfg(target_arch = "wasm32")] mut racks: Query<(Entity, &mut Rack)>,
    #[cfg(not(target_arch = "wasm32"))] #[allow(unused_variables)] racks: Query<(Entity, &mut Rack)>,
    #[allow(unused_variables)] time: Res<Time>,
) {
    #[cfg(target_arch = "wasm32")]
    {
        if !world.autotest {
            if let Ok(search) = js_sys::eval("location.search") {
                if let Some(s) = search.as_string() {
                    world.autotest = s.contains("autotest");
                }
            }
            if !world.autotest { return; }
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    { let _ = (&commands, &meshes, &mats, &econ, &build, &world, &racks, &time); return; }

    world.autotest_timer += time.delta_secs().min(0.1);
    if world.autotest_timer < 0.4 { return; }
    world.autotest_timer = 0.0;

    match world.autotest_step {
        0 => {
            econ.money -= RACK_COST;
            build.next_rack_id += 1;
            let id = build.next_rack_id;
            spawn_rack(&mut commands, &mut meshes, &mut mats,
                Vec3::new(-1.5, 0.0, -3.2), 0.0, id, &world);
            world.autotest_step = 1;
        }
        1 => {
            let Some((re, mut rack)) = racks.iter_mut().next()
                .map(|(e, r)| (e, r)) else { return };
            // (entity kept via re below)
            let re_copy = re;
            if rack.slots[0].is_none() && econ.money >= HardwareKind::Blade.cost() {
                econ.money -= HardwareKind::Blade.cost();
                rack.slots[0] = Some(HardwareKind::Blade);
            }
            drop(rack);
            install_hardware(&mut commands, &mut meshes, &mut mats, re_copy, 0, HardwareKind::Blade);
            world.autotest_step = 2;
        }
        2 => {
            if econ.total_earned > 0.0 {
                #[cfg(target_arch = "wasm32")]
                { let _ = js_sys::eval("window.__autotestDone=true"); }
                world.autotest_step = 3;
            }
        }
        _ => {}
    }
}
