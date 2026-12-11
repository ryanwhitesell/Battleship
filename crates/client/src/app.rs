//! Scenes, input handling and the match view.

use crate::{fx, scheme, table};
use crate::art::*;
use crate::audio::{Audio, Sfx};
use crate::net::{self, NetState};
use crate::theme::{self, Ambient, Theme};
use crate::ui::*;
use crate::console::{self, Assets};
use crate::world3d::{self, Cam, Fx3, Mb, Side, View};
use battleship_core::{
    AllyShip, ArenaCell, ClientMsg, Coord, Dir, Fleet, MoveAction, Mode, Orient, Phase, Placement, RoomInfo, RosterEntry, RuleSet, Rng,
    ServerMsg, ServerPacket, ShipKind, ShipReveal, ShipView, Weapon, ALL_SHIPS, MAX_BOARD, MAX_SHIPS, MIN_BOARD, UNLIMITED,
};
use macroquad::prelude::*;
use macroquad::rand::gen_range;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq)]
enum Scene {
    Splash,
    Menu,
    ModePick { host: bool },
    Options { host: bool },
    ArenaOptions { host: bool },
    Join,
    Backgrounds,
    Settings,
    ShipTypes,
    Connecting,
    Match,
}

#[derive(Clone, Copy)]
struct Mark {
    hit: bool,
    born: f64,
}

struct Proj {
    shot: u32,
    by_you: bool,
    /// Which board it comes down on: your own in a duel when you are the target, else the enemy's.
    side: Side,
    ship: Option<u8>,
    target: Coord,
    born: f64,
    delay: f32,
    dur: f32,
    sky_x: f32,
    last_smoke: f64,
}

struct Deco {
    from: Vec2,
    to: Vec2,
    born: f64,
    dur: f32,
    landed: bool,
}

struct Match {
    rules: RuleSet,
    code: String,
    phase: Phase,
    fleet: Vec<ShipView>,
    enemy_marks: HashMap<Coord, Mark>,
    own_marks: HashMap<Coord, Mark>,
    enemy_sunk: Vec<ShipReveal>,
    enemy_reveal: Vec<ShipReveal>,
    my_turn: bool,
    busy: bool,
    opp_ready: bool,
    opp_left: bool,
    ready_sent: bool,
    sel: Option<u8>,
    reticle: Option<Coord>,
    projs: Vec<Proj>,
    shake: f32,
    banner: Option<(String, f64, Color)>,
    won: Option<bool>,
    /// Queued shots (ship id, target), at most two.
    queue: Vec<(u8, Coord)>,
    placing: Vec<Option<(Coord, Orient)>>,
    /// Your fleet's make-up while deploying.
    kinds: Vec<ShipKind>,
    /// Still choosing ships in the fleet builder.
    building: bool,
    enemy_kinds: Vec<ShipKind>,
    pings_left: u8,
    ping_ready: u64,
    /// The next tap on enemy water sends a sonar ping.
    ping_armed: bool,
    /// Last sonar result: contacts, centre, radius, when.
    sonar: Option<(Vec<Coord>, Coord, i8, f64)>,
    /// An enemy sweep over your water: centre, radius, when.
    swept: Option<(Coord, i8, f64)>,
    held: Option<(u8, Orient)>,
    grab: i8,
    pickup: Option<(u8, Coord, Coord, Orient)>,
    ghost: Option<Coord>,
    last_orient: Orient,
    /// Latest fire order of each of your ships: target and when it was given.
    gun_orders: HashMap<u8, (Coord, f64)>,
    /// When each ship went down, keyed by (enemy?, ship id).
    sunk_at: HashMap<(bool, u8), f64>,
    your_shots: Vec<bool>,
    their_shots: Vec<bool>,
    battle_began: f64,
    over_at: Option<f64>,
    summary_hidden: bool,
    /// Arena: your seat, everyone aboard, your teammates' ships, whose turn it is and when it runs out.
    you: u8,
    roster: Vec<RosterEntry>,
    allies: Vec<AllyShip>,
    turn_who: Option<u8>,
    deadline: u64,
    /// Arena deployment zone (x, y, w, h) while placing by hand.
    zone: Option<(i8, i8, i8, i8)>,
    /// Arena: which captain each hit square belongs to.
    victim_at: HashMap<Coord, u8>,
}

impl Match {
    /// Arena: seats of the captains you are fighting (everyone but you and your team).
    fn foes(&self) -> Vec<u8> {
        let mine = self.roster.iter().find(|e| e.slot == self.you).map(|e| e.team);
        self.roster
            .iter()
            .filter(|e| e.slot != self.you && !(self.rules.teams > 0 && Some(e.team) == mine))
            .map(|e| e.slot)
            .collect()
    }

    /// Hull left across the whole enemy: 1.0 untouched, 0.0 everyone sunk. In an arena it is
    /// the hit squares of all foes against their combined size.
    fn enemy_hull(&self) -> f32 {
        if self.arena() {
            let foes = self.foes();
            let total: usize = self.kinds.iter().map(|k| k.len() as usize).sum::<usize>() * foes.len();
            let hit = self.enemy_marks.iter().filter(|(c, k)| k.hit && self.victim_at.get(*c).is_some_and(|v| foes.contains(v))).count();
            return (1.0 - hit as f32 / total.max(1) as f32).clamp(0.0, 1.0);
        }
        let hits = self.enemy_marks.values().filter(|k| k.hit).count();
        (1.0 - hits as f32 / self.enemy_kinds.iter().map(|k| k.len() as f32).sum::<f32>().max(1.0)).clamp(0.0, 1.0)
    }

    /// Fleet-status lamps: for each ship class, the share of foes that have lost theirs.
    fn foes_sunk(&self) -> Vec<f32> {
        let foes = self.foes();
        (0..self.kinds.len())
            .map(|i| {
                let lost = foes.iter().filter(|f| self.enemy_sunk.iter().any(|s| s.id == **f * 8 + i as u8)).count();
                lost as f32 / foes.len().max(1) as f32
            })
            .collect()
    }

    fn arena(&self) -> bool {
        self.rules.mode == Mode::Arena
    }

    fn name_of(&self, slot: u8) -> String {
        if slot == self.you {
            return "You".to_string();
        }
        match self.roster.iter().find(|e| e.slot == slot) {
            Some(e) if e.bot => format!("Bot {}", slot + 1),
            _ => format!("Player {}", slot + 1),
        }
    }

    fn new(rules: RuleSet, code: String) -> Self {
        let building = rules.budget > 0;
        let kinds = if building { vec![] } else { rules.standard_fleet() };
        Self {
            placing: vec![None; kinds.len()],
            kinds,
            building,
            enemy_kinds: rules.standard_fleet(),
            pings_left: rules.pings,
            ping_ready: 0,
            ping_armed: false,
            sonar: None,
            swept: None,
            rules,
            code,
            phase: Phase::Waiting,
            fleet: vec![],
            enemy_marks: HashMap::new(),
            own_marks: HashMap::new(),
            enemy_sunk: vec![],
            enemy_reveal: vec![],
            my_turn: false,
            busy: false,
            opp_ready: false,
            opp_left: false,
            ready_sent: false,
            sel: None,
            reticle: None,
            projs: vec![],
            shake: 0.0,
            banner: None,
            won: None,
            queue: vec![],
            held: None,
            grab: 0,
            pickup: None,
            ghost: None,
            last_orient: Orient::H,
            gun_orders: HashMap::new(),
            sunk_at: HashMap::new(),
            your_shots: vec![],
            their_shots: vec![],
            battle_began: 0.0,
            over_at: None,
            summary_hidden: false,
            you: 0,
            roster: vec![],
            allies: vec![],
            turn_who: None,
            deadline: 0,
            zone: None,
            victim_at: HashMap::new(),
        }
    }
}

#[derive(Clone, Copy)]
struct BoardRect {
    x: f32,
    y: f32,
    size: f32,
    hdr: f32,
    lab: f32,
    cell: f32,
    origin: Vec2,
}

impl BoardRect {
    fn new(x: f32, y: f32, size: f32) -> Self {
        let hdr = size * 0.07;
        let lab = size * 0.065;
        let cell = (size - lab) / 10.0;
        Self { x, y, size, hdr, lab, cell, origin: vec2(x + lab, y + hdr + lab) }
    }
    fn full(&self) -> Rect {
        Rect::new(self.x, self.y, self.size, self.size + self.hdr)
    }
    fn grid(&self) -> Rect {
        Rect::new(self.origin.x, self.origin.y, self.cell * 10.0, self.cell * 10.0)
    }
    fn corner(&self, c: Coord) -> Vec2 {
        self.origin + vec2(c.x as f32 * self.cell, c.y as f32 * self.cell)
    }
    fn center(&self, c: Coord) -> Vec2 {
        self.corner(c) + vec2(self.cell, self.cell) * 0.5
    }
    fn cell_at(&self, p: Vec2) -> Option<Coord> {
        let g = self.grid();
        if !g.contains(p) {
            return None;
        }
        Some(Coord::new(((p.x - g.x) / self.cell) as i8, ((p.y - g.y) / self.cell) as i8))
    }
}

struct Layout {
    cam: Cam,
    hud: Rect,
    top_h: f32,
}

pub struct App {
    scene: Scene,
    inp: Input,
    theme: usize,
    amb: Ambient,
    fx: Fx,
    audio: Audio,
    time: f64,
    shake_off: Vec2,
    m: Option<Match>,
    toast: Option<(String, f64)>,
    offset: i64,
    /// Open games last reported by the server, and when the list was last asked for.
    rooms: Vec<RoomInfo>,
    asked_rooms: f64,
    connected_at: f64,
    /// The host's custom settings.
    custom: RuleSet,
    /// The host's arena settings.
    arena: RuleSet,
    /// Playing an arena against the computer: bots still to seat when the room opens.
    fill_bots: Option<u8>,
    /// In-game menu: 0 closed, 1 menu, 2 "leave the battle?".
    pause: u8,
    rmb_down: Option<Vec2>,
    /// A right click that wasn't a camera drag, this frame.
    right_click: Option<Vec2>,
    conn_active: bool,
    connect_started: f64,
    deco: Vec<Deco>,
    next_deco: f64,
    view: View,
    view_prev: View,
    view_t0: f64,
    fx3: Fx3,
    // settings
    grid: bool,
    /// Raised 3D hole rims and ridges on the console boards; off for slower tablets.
    detail: bool,
    /// The console colours changed; repaint its textures at the start of the next frame.
    repaint: bool,
    /// The font atlas has been filled; done once, on the first frame.
    font_ready: bool,
    /// Smoothed needle positions: enemy hull, own hull, accuracy, readiness.
    gauges: [f32; 4],
    needle_speed: [f32; 4],
    realistic: bool,
    direct: bool,
    queueing: bool,
    /// Ship types allowed in games this player hosts, as `RuleSet::ships`.
    ships: u8,
    settings_open: bool,
    // user camera
    zoom: f32,
    pan: Vec2,
    last_pinch: Option<(f32, Vec2)>,
    prev_pos: Vec2,
    multi_touch: bool,
    ctrl_rect: Rect,
    assets: Option<Assets>,
    console: bool,
    yaw: f32,
    pitch_off: f32,
    strip_letter: bool,
}

/// Seconds your turrets spend swinging onto a target before the shell leaves.
const GUN_TRAIN: f32 = 0.45;

/// How long a ship takes to settle once sunk.
const SINK_TIME: f32 = 4.5;

fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn ui_k() -> f32 {
    (screen_width().min(screen_height()) / 640.0).clamp(0.85, 1.7)
}

fn weapon_cells(w: Weapon) -> &'static [(i8, i8)] {
    w.offsets()
}

impl App {
    pub fn new() -> Self {
        macroquad::rand::srand((get_time() * 1e6) as u64 ^ 0xB47713);
        let theme = net::store_get(net::KEY_THEME).map(|v| v as usize % theme::COUNT).unwrap_or(0);
        let sound = net::store_get(net::KEY_SOUND).map(|v| v != 0).unwrap_or(true);
        Self {
            scene: Scene::Splash,
            inp: Input::default(),
            theme,
            amb: Ambient::new(),
            fx: Fx::default(),
            audio: Audio::new(sound),
            time: 0.0,
            shake_off: Vec2::ZERO,
            m: None,
            toast: None,
            offset: 0,
            rooms: vec![],
            asked_rooms: 0.0,
            connected_at: 0.0,
            custom: RuleSet::for_mode(Mode::Custom),
            arena: RuleSet::for_mode(Mode::Arena),
            fill_bots: None,
            pause: 0,
            rmb_down: None,
            right_click: None,
            conn_active: false,
            connect_started: 0.0,
            deco: vec![],
            next_deco: 1.0,
            view: View::Overview,
            view_prev: View::Overview,
            view_t0: -10.0,
            fx3: Fx3::default(),
            grid: net::store_get(net::KEY_GRID).map(|v| v != 0).unwrap_or(true),
            detail: net::store_get(net::KEY_DETAIL).map(|v| v != 0).unwrap_or(true),
            gauges: [0.0; 4],
            needle_speed: [0.0; 4],
            font_ready: false,
            repaint: {
                scheme::set_ship(net::store_get(net::KEY_SKIN).unwrap_or(0).max(0) as usize);
                scheme::set(net::store_get(net::KEY_SCHEME).unwrap_or(0).max(0) as usize);
                false
            },
            realistic: net::store_get(net::KEY_COMIC).map(|v| v == 0).unwrap_or(true),
            direct: net::store_get(net::KEY_DIRECT).map(|v| v != 0).unwrap_or(false),
            queueing: net::store_get(net::KEY_QUEUE).map(|v| v != 0).unwrap_or(true),
            ships: net::store_get(net::KEY_SHIPS).map(|v| v as u8).filter(|v| *v != 0).unwrap_or(ALL_SHIPS),
            settings_open: false,
            zoom: 1.0,
            pan: Vec2::ZERO,
            last_pinch: None,
            prev_pos: Vec2::ZERO,
            multi_touch: false,
            ctrl_rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            assets: None,
            console: net::store_get(net::KEY_BOARD).map(|v| v != 0).unwrap_or(true),
            yaw: 0.0,
            pitch_off: 0.0,
            strip_letter: true,
        }
    }

    fn srv_now(&self) -> u64 {
        ((self.time * 1000.0) as i64 + self.offset).max(0) as u64
    }

    fn toast(&mut self, s: &str) {
        self.toast = Some((s.to_string(), self.time));
    }

    fn th(&self) -> Theme {
        theme::theme(self.theme)
    }

    // ---------------------------------------------------------------- frame

    pub async fn frame(&mut self) {
        world3d::set_hd(self.detail);
        if std::mem::take(&mut self.repaint) {
            self.assets = None;
        }
        if self.assets.is_none() {
            self.assets = Some(Assets::new());
        }
        if !std::mem::replace(&mut self.font_ready, true) {
            warm_font();
        }
        let dt = get_frame_time().min(0.05);
        self.time = get_time();
        self.inp = Input::poll(&self.inp);
        self.audio.pump();

        for pk in net::poll() {
            self.on_packet(pk);
        }
        // a right click is a press and release without dragging; dragging turns the camera
        self.right_click = None;
        let mouse = Vec2::from(mouse_position());
        if is_mouse_button_pressed(MouseButton::Right) {
            self.rmb_down = Some(mouse);
        }
        if is_mouse_button_released(MouseButton::Right) {
            if let Some(from) = self.rmb_down.take() {
                if from.distance(mouse) < 9.0 {
                    self.right_click = Some(mouse);
                }
            }
        }
        // board art follows the match; repaint before anything is queued for drawing
        world3d::set_board(self.m.as_ref().map_or(10, |m| m.rules.board as i32));
        let enemy = self.m.as_ref().map_or_else(|| ShipKind::CLASSIC.to_vec(), |m| m.enemy_kinds.clone());
        if let Some(a) = self.assets.as_mut() {
            a.sync(&enemy);
        }
        if self.conn_active && net::state() == NetState::Closed {
            self.conn_active = false;
            if matches!(self.scene, Scene::Connecting | Scene::Match) {
                self.toast("Connection lost");
                self.scene = Scene::Menu;
                self.m = None;
            }
        }
        if self.scene == Scene::Connecting && self.time - self.connect_started > 10.0 {
            net::close();
            self.conn_active = false;
            self.toast("Couldn't reach the server");
            self.scene = Scene::Menu;
        }

        let sh = self.m.as_ref().map(|m| m.shake).unwrap_or(0.0);
        self.shake_off = if sh > 0.01 { vec2(gen_range(-1.0, 1.0), gen_range(-1.0, 1.0)) * sh * 2.25 } else { Vec2::ZERO };
        if let Some(m) = self.m.as_mut() {
            m.shake = (m.shake - dt * 2.4).max(0.0);
        }

        let tap = if self.inp.pressed && self.scene != Scene::Match { Some(self.inp.pos) } else { None };
        self.amb.update(dt, self.theme, tap, &mut self.fx);
        let in_battle = self.scene == Scene::Match
            && self.m.as_ref().map(|m| matches!(m.phase, Phase::Placement | Phase::Battle | Phase::Over { .. })).unwrap_or(false);
        if !in_battle {
            self.amb.draw(self.theme, self.time as f32);
        }
        if self.scene == Scene::Match {
            self.update_match_fx(dt);
            self.update_gauges(dt);
        }
        self.fx.update(dt);
        self.fx3.update(dt);

        let th = self.th();
        match self.scene {
            Scene::Splash => self.splash(&th),
            Scene::Menu => self.menu(&th),
            Scene::ModePick { host } => self.mode_pick(&th, host),
            Scene::Options { host } => self.options(&th, host),
            Scene::ArenaOptions { host } => self.arena_options(&th, host),
            Scene::Join => self.join(&th),
            Scene::Backgrounds => self.backgrounds(&th),
            Scene::Settings => self.settings_scene(&th),
            Scene::ShipTypes => self.ship_types(&th),
            Scene::Connecting => self.connecting(&th),
            Scene::Match => self.match_scene(&th),
        }
        self.fx.draw();
        self.draw_toast();
    }

    fn draw_toast(&mut self) {
        if let Some((s, t0)) = &self.toast {
            let age = (self.time - t0) as f32;
            if age > 3.2 {
                self.toast = None;
                return;
            }
            let k = ui_k();
            let size = 22.0 * k;
            let d = measure(s, size);
            let (w, h) = (d.width + 40.0 * k, 46.0 * k);
            let x = (screen_width() - w) / 2.0;
            let y = screen_height() - h - 24.0 * k - (1.0 - (age * 6.0).min(1.0)) * 20.0;
            fill_round(x, y, w, h, 14.0, Color::new(0.05, 0.05, 0.08, 0.92));
            text_c(s, x + w / 2.0, y + h / 2.0, size, WHITE);
        }
    }

    fn btn_style(&self, th: &Theme) -> Btn {
        Btn { fill: lerp_c(th.accent, BLACK, 0.35), text: WHITE }
    }

    fn title(&self, th: &Theme, y: f32) {
        let k = ui_k();
        let w = screen_width();
        let size = (w * 0.115).clamp(44.0, 120.0 * k);
        text_c("BATTLESHIP", w / 2.0 + 3.0, y + 4.0, size, Color::new(0.0, 0.0, 0.0, 0.45));
        text_c("BATTLESHIP", w / 2.0, y, size, th.text);
        let bar = size * 0.05;
        draw_rectangle(w / 2.0 - size * 2.2, y + size * 0.62, size * 4.4, bar, th.accent);
    }

    // --------------------------------------------------------------- scenes

    fn splash(&mut self, th: &Theme) {
        let (w, h) = (screen_width(), screen_height());
        self.title(th, h * 0.36);
        let pulse = 0.6 + 0.4 * (self.time as f32 * 3.0).sin();
        text_c("TAP TO START", w / 2.0, h * 0.62, 34.0 * ui_k(), alpha(th.text, pulse));
        text_c("Turn up the sound", w / 2.0, h * 0.62 + 40.0 * ui_k(), 20.0 * ui_k(), alpha(th.dim, 0.9));
        if self.inp.released {
            self.audio.start_loading();
            self.scene = Scene::Menu;
        }
    }

    fn menu(&mut self, th: &Theme) {
        let (w, h) = (screen_width(), screen_height());
        let k = ui_k();
        self.run_deco();
        self.title(th, h * 0.17);
        let bw = (w * 0.88).min(500.0 * k);
        let items = [
            ("Play vs Computer", "Solo battle, any ruleset", rgb(60, 150, 220)),
            ("Host a Room", "Friends join with a code", rgb(70, 190, 120)),
            ("Join a Room", "Browse open games", rgb(235, 170, 60)),
            ("Backgrounds", "Pick the sea and sky", rgb(170, 120, 230)),
            ("Settings", "Board, sound and graphics", rgb(150, 160, 176)),
        ];
        let gap = (h * 0.014).max(8.0);
        let bh = ((h * 0.6 - gap * 4.0) / 5.0).clamp(48.0, 82.0 * k);
        let mut y = h * 0.33;
        let x = (w - bw) / 2.0;
        let mut next = None;
        for (i, (title, sub, accent)) in items.iter().enumerate() {
            let r = Rect::new(x, y, bw, bh);
            let hot = self.inp.down && r.contains(self.inp.press_pos) && r.contains(self.inp.pos);
            panel(r.x, r.y, r.w, r.h, bh * 0.26);
            if hot {
                fill_round(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 2.0, bh * 0.26, Color::new(1.0, 1.0, 1.0, 0.10));
            }
            fill_round(r.x + 10.0, r.y + bh * 0.2, 5.0, bh * 0.6, 2.5, *accent);
            text_l(title, r.x + 30.0, r.y + bh * 0.37, (bh * 0.34).min(26.0 * k), WHITE);
            text_l(sub, r.x + 30.0, r.y + bh * 0.7, (bh * 0.22).min(17.0 * k), alpha(th.dim, 0.95));
            text_c(">", r.x + r.w - bh * 0.5, r.y + bh * 0.5, bh * 0.4, alpha(*accent, 0.95));
            if self.inp.tapped_in(r) {
                next = Some(i);
            }
            y += bh + gap;
        }
        match next {
            Some(0) => {
                self.audio.play(Sfx::Tap);
                self.scene = Scene::ModePick { host: false };
            }
            Some(1) => {
                self.audio.play(Sfx::Tap);
                self.scene = Scene::ModePick { host: true };
            }
            Some(2) => {
                self.audio.play(Sfx::Tap);
                self.rooms.clear();
                self.asked_rooms = 0.0;
                self.connected_at = self.time;
                self.conn_active = false;
                net::connect();
                self.scene = Scene::Join;
            }
            Some(3) => {
                self.audio.play(Sfx::Tap);
                self.scene = Scene::Backgrounds;
            }
            Some(4) => {
                self.audio.play(Sfx::Tap);
                self.scene = Scene::Settings;
            }
            _ => {}
        }
    }

    /// Toggle rows shared by the Settings screen and the in-game overlay.
    fn settings_rows(&mut self, th: &Theme, x: f32, y0: f32, w: f32, row_h: f32) -> f32 {
        let k = ui_k();
        let inp = self.inp;
        let two = screen_width() > screen_height();
        let gap = 10.0 * k;
        let (full, left) = (w, x);
        let w = if two { (full - gap) / 2.0 } else { full };
        let mut y = y0;
        let types = format!("{} OF {}", self.ships.count_ones(), ShipKind::CATALOG.len());
        let rows: [(&str, &str, bool, &str, &str); 10] = [
            ("Board", "Talking Battleship console, or open sea", self.console, "CONSOLE", "SEA"),
            ("Sound", "Sound effects", self.audio.enabled, "ON", "OFF"),
            ("Grid lines", "Targeting grid projected onto the water", self.grid, "ON", "OFF"),
            ("Missiles", "Realistic missiles with full explosions", self.realistic, "REAL", "COMIC"),
            ("Direct fire", "Select a ship, then tap the board to fire at once", self.direct, "ON", "OFF"),
            ("Shot queue", "Queue up to 2 shots while waiting", self.queueing, "ON", "OFF"),
            ("Graphics detail", "LOW: simpler ships and boards for slower tablets", self.detail, "HIGH", "LOW"),
            ("Board skin", "Case, tape, water and grid colors", true, scheme::name(), ""),
            ("Ship skin", "Paint job for the fleets", true, scheme::SHIP_SKINS[scheme::ship()], ""),
            ("Ship types", "Choose which ships join the fleets", true, &types, ""),
        ];
        // ship types only shape new games, so the in-match list leaves them out
        let shown = if self.scene == Scene::Settings { 10 } else { 9 };
        for (i, (name, desc, on, t_on, t_off)) in rows.iter().take(shown).enumerate() {
            let (x, row) = if two { (left + (i / 5) as f32 * (w + gap), i % 5) } else { (left, i) };
            y = y0 + row as f32 * (row_h + 7.0 * k);
            panel(x, y, w, row_h, 12.0);
            text_l(name, x + 16.0 * k, y + row_h * 0.34, (row_h * 0.36).min(26.0 * k), th.text);
            let bw = (w * 0.26).max(90.0);
            let mut small = (row_h * 0.22).clamp(10.0, 16.0 * k);
            let room = w - bw - 40.0 * k;
            let wide = measure(desc, small).width;
            if wide > room {
                small *= room / wide;
            }
            text_l(desc, x + 16.0 * k, y + row_h * 0.74, small, th.dim);
            let r = Rect::new(x + w - bw - 12.0 * k, y + row_h * 0.15, bw, row_h * 0.7);
            let fill = if *on { rgb(30, 140, 80) } else { rgb(90, 96, 108) };
            if button(&inp, r, if *on { t_on } else { t_off }, true, &Btn { fill, text: WHITE }, r.h * 0.42) {
                if i == 9 {
                    self.audio.play(Sfx::Tap);
                    self.scene = Scene::ShipTypes;
                } else {
                    self.toggle_setting(i);
                }
            }
                    }
        y
    }

    /// Flips one row of the settings list (same indexes as `settings_rows`).
    fn toggle_setting(&mut self, i: usize) {
        self.audio.play(Sfx::Tap);
        match i {
            0 => {
                self.console = !self.console;
                net::store_set(net::KEY_BOARD, self.console as i32);
            }
            1 => {
                let v = !self.audio.enabled;
                self.audio.set_enabled(v);
                net::store_set(net::KEY_SOUND, v as i32);
            }
            2 => {
                self.grid = !self.grid;
                net::store_set(net::KEY_GRID, self.grid as i32);
            }
            3 => {
                self.realistic = !self.realistic;
                net::store_set(net::KEY_COMIC, (!self.realistic) as i32);
            }
            4 => {
                self.direct = !self.direct;
                net::store_set(net::KEY_DIRECT, self.direct as i32);
            }
            5 => {
                self.queueing = !self.queueing;
                net::store_set(net::KEY_QUEUE, self.queueing as i32);
            }
            6 => {
                self.detail = !self.detail;
                net::store_set(net::KEY_DETAIL, self.detail as i32);
            }
            8 => {
                scheme::set_ship(scheme::ship() + 1);
                net::store_set(net::KEY_SKIN, scheme::ship() as i32);
            }
            _ => {
                scheme::set(scheme::get() + 1);
                net::store_set(net::KEY_SCHEME, scheme::get() as i32);
                self.repaint = true;
            }
        }
    }

    fn settings_scene(&mut self, th: &Theme) {
        let (w, h) = (screen_width(), screen_height());
        let k = ui_k();
        text_c("Settings", w / 2.0, h * 0.09, 40.0 * k, th.text);
        let two = w > h;
        let pw = if two { (w * 0.95).min(1080.0 * k) } else { (w * 0.92).min(640.0 * k) };
        let row_h = ((h * 0.62) / if two { 5.8 } else { 11.2 }).clamp(34.0, 80.0 * k);
        let x = (w - pw) / 2.0;
        self.settings_rows(th, x, h * 0.17, pw, row_h);
        let bh = (h * 0.08).clamp(46.0, 66.0 * k);
        if button(&self.inp, Rect::new((w - pw * 0.5) / 2.0, h - bh - 18.0 * k, pw * 0.5, bh), "Back", true, &Btn { fill: rgb(48, 74, 110), text: WHITE }, bh * 0.42) {
            self.audio.play(Sfx::Tap);
            self.scene = Scene::Menu;
        }
    }

    /// One switch per ship type.
    fn ship_types(&mut self, th: &Theme) {
        let (w, h) = (screen_width(), screen_height());
        let k = ui_k();
        let inp = self.inp;
        text_c("Ship types", w / 2.0, h * 0.07, 36.0 * k, th.text);
        text_c("For games you host or play against the computer", w / 2.0, h * 0.07 + 30.0 * k, (18.0 * k).min(w * 0.036), th.dim);
        let pw = (w * 0.94).min(640.0 * k);
        let x = (w - pw) / 2.0;
        let rh = ((h * 0.66) / ShipKind::CATALOG.len() as f32 - 6.0).min(66.0 * k);
        let mut flip = None;
        for (i, kind) in ShipKind::CATALOG.iter().enumerate() {
            let y = h * 0.16 + i as f32 * (rh + 6.0);
            let on = self.ships & (1 << *kind as u8) != 0;
            panel(x, y, pw, rh, 10.0);
            text_l(kind.name(), x + 14.0, y + rh * 0.5, (rh * 0.42).min(22.0 * k), if on { th.text } else { th.dim });
            let ps = (rh * 0.34).min(pw * 0.032);
            pips(x + pw * 0.43, y + rh * 0.5 - ps * 0.5, kind.len(), ps, on);
            let bw = (pw * 0.2).max(80.0);
            let r = Rect::new(x + pw - bw - 8.0, y + 5.0, bw, rh - 10.0);
            let fill = if on { rgb(30, 140, 80) } else { rgb(90, 96, 108) };
            if button(&inp, r, if on { "ON" } else { "OFF" }, true, &Btn { fill, text: WHITE }, r.h * 0.46) {
                flip = Some(*kind);
            }
        }
        let bh = (h * 0.08).clamp(44.0, 60.0 * k);
        let by = h - bh - 14.0;
        let mut next = self.ships;
        if let Some(kind) = flip {
            self.audio.play(Sfx::Tap);
            next ^= 1 << kind as u8;
            if next == 0 {
                next = self.ships;
                self.toast = Some(("Keep at least one ship type on".to_string(), self.time));
            }
        }
        if button(&inp, Rect::new(x, by, pw * 0.48, bh), "All on", self.ships != ALL_SHIPS, &Btn { fill: rgb(48, 74, 110), text: WHITE }, bh * 0.4) {
            self.audio.play(Sfx::Tap);
            next = ALL_SHIPS;
        }
        if next != self.ships {
            self.ships = next;
            net::store_set(net::KEY_SHIPS, next as i32);
        }
        if button(&inp, Rect::new(x + pw * 0.52, by, pw * 0.48, bh), "Back", true, &Btn { fill: rgb(60, 70, 84), text: WHITE }, bh * 0.4) {
            self.audio.play(Sfx::Tap);
            self.scene = Scene::Settings;
        }
    }

    /// Decorative bombs lobbing across the title screen.
    fn run_deco(&mut self) {
        let (w, h) = (screen_width(), screen_height());
        if self.time > self.next_deco {
            self.next_deco = self.time + gen_range(1.6, 3.2);
            let from = vec2(-40.0, gen_range(0.55, 0.9) * h);
            let to = vec2(gen_range(0.2, 0.9) * w, gen_range(0.62, 0.95) * h);
            self.deco.push(Deco { from, to, born: self.time, dur: 1.7, landed: false });
        }
        let cell = (w.min(h) * 0.07).max(30.0);
        let time = self.time;
        let mut splashes = vec![];
        for d in self.deco.iter_mut() {
            let u = ((time - d.born) as f32 / d.dur).clamp(0.0, 1.0);
            let ground = d.from + (d.to - d.from) * u;
            let hm = (d.to - d.from).length() * 0.35;
            let pos = ground - vec2(0.0, 4.0 * u * (1.0 - u) * hm);
            let dir = ((d.to - d.from) + vec2(0.0, -hm * 4.0 * (1.0 - 2.0 * u))).normalize_or_zero();
            if u < 1.0 {
                draw_ellipse(ground.x, ground.y, cell * 0.3, cell * 0.12, 0.0, Color::new(0.0, 0.0, 0.0, 0.25));
                draw_bomb(pos, dir, cell * 0.28 * (1.0 + 0.8 * 4.0 * u * (1.0 - u)), time as f32);
            } else if !d.landed {
                d.landed = true;
                splashes.push(d.to);
            }
        }
        for p in splashes {
            self.fx.splash(p, cell);
        }
        self.deco.retain(|d| time - d.born < d.dur as f64 + 0.05);
    }

    fn mode_pick(&mut self, th: &Theme, host: bool) {
        let (w, h) = (screen_width(), screen_height());
        let k = ui_k();
        text_c(if host { "Host a room" } else { "Play vs Computer" }, w / 2.0, h * 0.1, 40.0 * k, th.text);
        text_c("Choose a ruleset", w / 2.0, h * 0.1 + 36.0 * k, 22.0 * k, th.dim);
        let portrait = h > w;
        let m = 10.0 * k;
        let mut modes: Vec<Mode> = Mode::ALL.to_vec();
        modes.push(Mode::Arena);
        let count = modes.len() as f32;
        let (cw, ch) = if portrait { (w - 2.0 * m, (h * 0.64 - m * count) / count) } else { ((w - m * (count + 1.0)) / count, h * 0.46) };
        let y0 = h * 0.2;
        let mut chosen = None;
        for (i, mode) in modes.iter().enumerate() {
            let r = if portrait { Rect::new(m, y0 + i as f32 * (ch + m), cw, ch) } else { Rect::new(m + i as f32 * (cw + m), y0, cw, ch) };
            let hot = self.inp.down && r.contains(self.inp.press_pos) && r.contains(self.inp.pos);
            let base = [rgb(36, 84, 130), rgb(170, 110, 30), rgb(60, 100, 70), rgb(150, 50, 40), rgb(92, 62, 130), rgb(24, 112, 116)][i];
            fill_round(r.x, r.y + 5.0, r.w, r.h, 16.0, Color::new(0.0, 0.0, 0.0, 0.3));
            fill_round(r.x - 1.5, r.y - 1.5, r.w + 3.0, r.h + 3.0, 17.5, Color::new(1.0, 1.0, 1.0, 0.30));
            fill_round(r.x, r.y, r.w, r.h, 16.0, if hot { lerp_c(base, BLACK, 0.3) } else { base });
            fill_round(r.x + 4.0, r.y + 4.0, r.w - 8.0, r.h * 0.3, 13.0, Color::new(1.0, 1.0, 1.0, 0.09));
            let title = (r.w * 0.2).min(r.h * 0.3).min(30.0 * k);
            text_c(mode.name(), r.x + r.w / 2.0, r.y + r.h * if portrait { 0.28 } else { 0.16 }, title, WHITE);
            let small = if portrait { (r.h * 0.19).min(18.0 * k) } else { (r.w * 0.1).min(19.0 * k) };
            wrap_text(mode.blurb(), r.x + r.w * 0.07, r.y + r.h * if portrait { 0.62 } else { 0.36 }, r.w * 0.86, small, alpha(WHITE, 0.92));
            if self.inp.tapped_in(r) {
                chosen = Some(*mode);
            }
        }
        if button(&self.inp, Rect::new(m, h - 64.0 * k, 130.0 * k, 50.0 * k), "Back", true, &Btn { fill: rgb(60, 70, 84), text: WHITE }, 24.0 * k) {
            self.scene = Scene::Menu;
        }
        if let Some(mode) = chosen {
            self.audio.play(Sfx::Tap);
            if mode == Mode::Arena {
                self.scene = Scene::ArenaOptions { host };
            } else if mode == Mode::Custom {
                self.scene = Scene::Options { host };
            } else {
                self.begin(ClientMsg::CreateRoom { rules: RuleSet::for_mode(mode), vs_bot: !host });
            }
        }
    }

    /// The custom-game switches.
    fn options(&mut self, th: &Theme, host: bool) {
        let (w, h) = (screen_width(), screen_height());
        let k = ui_k();
        text_c("Custom game", w / 2.0, h * 0.08, 36.0 * k, th.text);
        let c = self.custom;
        let on = |b: bool| if b { "ON".to_string() } else { "OFF".to_string() };
        let pings = match c.pings {
            0 => "OFF".to_string(),
            UNLIMITED => "UNLIMITED".to_string(),
            n => n.to_string(),
        };
        let rows: [(&str, String); 7] = [
            ("Board size", format!("{0} x {0}", c.board)),
            ("Turns", if c.realtime { "REAL TIME".into() } else { "TURN BASED".into() }),
            ("Moving ships", on(c.moving)),
            ("Special weapons", on(c.specials)),
            ("Sonar pings", pings),
            ("Fleet", if c.budget == 0 { "STANDARD".into() } else { format!("BUILD: {} PTS", c.budget) }),
            ("Hit shoots again", if c.realtime { "-".into() } else { on(c.hit_again) }),
        ];
        let pw = (w * 0.94).min(640.0 * k);
        let x = (w - pw) / 2.0;
        let rh = ((h * 0.66) / 7.6).min(66.0 * k);
        let style = Btn { fill: rgb(48, 74, 110), text: WHITE };
        let mut step: Option<(usize, i32)> = None;
        for (i, (name, value)) in rows.iter().enumerate() {
            let y = h * 0.14 + i as f32 * (rh + 6.0);
            panel(x, y, pw, rh, 10.0);
            text_l(name, x + 14.0, y + rh * 0.5, (rh * 0.4).min(22.0 * k), th.text);
            let bs = rh - 10.0;
            let minus = Rect::new(x + pw * 0.46, y + 5.0, bs, bs);
            let plus = Rect::new(x + pw - bs - 8.0, y + 5.0, bs, bs);
            let enabled = !(i == 6 && c.realtime);
            if button(&self.inp, minus, "<", enabled, &style, bs * 0.55) {
                step = Some((i, -1));
            }
            if button(&self.inp, plus, ">", enabled, &style, bs * 0.55) {
                step = Some((i, 1));
            }
            text_c(value, (minus.x + minus.w + plus.x) / 2.0, y + rh * 0.5, (rh * 0.38).min(21.0 * k), rgb(255, 220, 130));
        }
        if let Some((i, d)) = step {
            self.audio.play(Sfx::Tap);
            let cycle = |list: &[u16], v: u16| -> u16 {
                let at = list.iter().position(|x| *x == v).unwrap_or(0) as i32;
                list[(at + d).rem_euclid(list.len() as i32) as usize]
            };
            let r = &mut self.custom;
            match i {
                0 => r.board = (r.board as i32 + d).clamp(MIN_BOARD as i32, MAX_BOARD as i32) as i8,
                1 => r.realtime = !r.realtime,
                2 => r.moving = !r.moving,
                3 => r.specials = !r.specials,
                4 => r.pings = cycle(&[0, 3, 6, 10, UNLIMITED as u16], r.pings as u16) as u8,
                5 => r.budget = cycle(&[0, 20, 28, 40, 56, 75], r.budget),
                _ => r.hit_again = !r.hit_again,
            }
        }
        let bh = (h * 0.08).clamp(44.0, 60.0 * k);
        if button(&self.inp, Rect::new(x, h - bh - 14.0, pw * 0.32, bh), "Back", true, &Btn { fill: rgb(60, 70, 84), text: WHITE }, bh * 0.42) {
            self.scene = Scene::ModePick { host };
        }
        if button(&self.inp, Rect::new(x + pw * 0.36, h - bh - 14.0, pw * 0.64, bh), if host { "Open room" } else { "Start battle" }, true, &Btn { fill: rgb(30, 140, 80), text: WHITE }, bh * 0.45) {
            self.audio.play(Sfx::Tap);
            let rules = self.custom.sanitized();
            self.begin(ClientMsg::CreateRoom { rules, vs_bot: !host });
        }
    }

    /// The arena switches: how many captains, teams, board, turns, deployment and the usual extras.
    fn arena_options(&mut self, th: &Theme, host: bool) {
        let (w, h) = (screen_width(), screen_height());
        let k = ui_k();
        text_c("Arena", w / 2.0, h * 0.07, 36.0 * k, th.text);
        text_c(if host { "Up to eight captains on one shared sea" } else { "Captains counts you; computer captains fill the rest" }, w / 2.0, h * 0.07 + 30.0 * k, 19.0 * k, th.dim);
        let c = self.arena;
        let on = |b: bool| if b { "ON".to_string() } else { "OFF".to_string() };
        let pings = match c.pings {
            0 => "OFF".to_string(),
            UNLIMITED => "UNLIMITED".to_string(),
            n => n.to_string(),
        };
        let rows: [(&str, String, bool); 10] = [
            (if host { "Captains (max)" } else { "Captains" }, c.players.to_string(), true),
            ("Teams", if c.teams == 0 { "NONE".into() } else { format!("{} TEAMS", c.teams) }, true),
            ("Board size", format!("{0} x {0}", c.board), true),
            ("Turns", if c.realtime { "REAL TIME".into() } else { "IN TURN".into() }, true),
            ("Deployment", if c.random_place { "RANDOM".into() } else { "OWN ZONES".into() }, true),
            ("Queue shots", if c.realtime { "-".into() } else { on(c.queue) }, !c.realtime),
            ("Moving ships", on(c.moving), true),
            ("Special weapons", on(c.specials), true),
            ("Sonar pings", pings, true),
            ("Hit shoots again", if c.realtime { "-".into() } else { on(c.hit_again) }, !c.realtime),
        ];
        let wide = w > h * 1.1;
        let cols = if wide { 2 } else { 1 };
        let per = rows.len().div_ceil(cols);
        let pw = if wide { (w * 0.96).min(1100.0 * k) } else { (w * 0.94).min(640.0 * k) };
        let x0 = (w - pw) / 2.0;
        let cw = (pw - if wide { 14.0 } else { 0.0 }) / cols as f32;
        let rh = ((h * 0.66) / (per as f32 + 0.6)).min(66.0 * k);
        let style = Btn { fill: rgb(48, 74, 110), text: WHITE };
        let mut step: Option<(usize, i32)> = None;
        for (i, (name, value, enabled)) in rows.iter().enumerate() {
            let (col, row) = (i / per, i % per);
            let x = x0 + col as f32 * (cw + 14.0);
            let y = h * 0.16 + row as f32 * (rh + 6.0);
            panel(x, y, cw, rh, 10.0);
            text_l(name, x + 12.0, y + rh * 0.5, (rh * 0.38).min(21.0 * k), th.text);
            let bs = rh - 10.0;
            let minus = Rect::new(x + cw * 0.5, y + 5.0, bs, bs);
            let plus = Rect::new(x + cw - bs - 8.0, y + 5.0, bs, bs);
            if button(&self.inp, minus, "<", *enabled, &style, bs * 0.55) {
                step = Some((i, -1));
            }
            if button(&self.inp, plus, ">", *enabled, &style, bs * 0.55) {
                step = Some((i, 1));
            }
            text_c(value, (minus.x + minus.w + plus.x) / 2.0, y + rh * 0.5, (rh * 0.36).min(19.0 * k), rgb(255, 220, 130));
        }
        if let Some((i, d)) = step {
            self.audio.play(Sfx::Tap);
            let cycle = |list: &[u16], v: u16| -> u16 {
                let at = list.iter().position(|x| *x == v).unwrap_or(0) as i32;
                list[(at + d).rem_euclid(list.len() as i32) as usize]
            };
            let r = &mut self.arena;
            match i {
                0 => r.players = (r.players as i32 + d).clamp(2, battleship_core::MAX_PLAYERS as i32) as u8,
                1 => {
                    let mut opts: Vec<u16> = vec![0];
                    opts.extend(2..=(r.players / 2).min(4) as u16);
                    r.teams = cycle(&opts, r.teams as u16) as u8;
                }
                2 => r.board = (r.board as i32 + d).clamp(MIN_BOARD as i32, MAX_BOARD as i32) as i8,
                3 => r.realtime = !r.realtime,
                4 => r.random_place = !r.random_place,
                5 => r.queue = !r.queue,
                6 => r.moving = !r.moving,
                7 => r.specials = !r.specials,
                8 => r.pings = cycle(&[0, 3, 6, 10, UNLIMITED as u16], r.pings as u16) as u8,
                _ => r.hit_again = !r.hit_again,
            }
            *r = r.sanitized();
        }
        let bh = (h * 0.08).clamp(44.0, 60.0 * k);
        let bx = (w - pw.min(640.0 * k)) / 2.0;
        let bw = pw.min(640.0 * k);
        if button(&self.inp, Rect::new(bx, h - bh - 14.0, bw * 0.32, bh), "Back", true, &Btn { fill: rgb(60, 70, 84), text: WHITE }, bh * 0.42) {
            self.scene = Scene::ModePick { host };
        }
        if button(&self.inp, Rect::new(bx + bw * 0.36, h - bh - 14.0, bw * 0.64, bh), if host { "Open room" } else { "Start battle" }, true, &Btn { fill: rgb(30, 140, 80), text: WHITE }, bh * 0.45) {
            self.audio.play(Sfx::Tap);
            let rules = self.arena.sanitized();
            // against the computer: once the room exists, seat the bots and start at once
            self.fill_bots = (!host).then_some(rules.players - 1);
            self.begin(ClientMsg::CreateRoom { rules, vs_bot: false });
        }
    }

    fn begin(&mut self, mut msg: ClientMsg) {
        // whatever the mode, a room is opened with this player's ship types
        if let ClientMsg::CreateRoom { rules, .. } = &mut msg {
            rules.ships = self.ships;
        }
        net::connect();
        net::send(&msg);
        self.conn_active = true;
        self.connect_started = self.time;
        self.scene = Scene::Connecting;
    }

    fn connecting(&mut self, th: &Theme) {
        let (w, h) = (screen_width(), screen_height());
        let k = ui_k();
        let dots = ".".repeat(1 + (self.time * 3.0) as usize % 3);
        text_c(&format!("Connecting{dots}"), w / 2.0, h * 0.45, 40.0 * k, th.text);
        if button(&self.inp, Rect::new(w / 2.0 - 90.0 * k, h * 0.55, 180.0 * k, 54.0 * k), "Cancel", true, &Btn { fill: rgb(60, 70, 84), text: WHITE }, 24.0 * k) {
            net::close();
            self.conn_active = false;
            self.scene = Scene::Menu;
        }
    }

    /// The server browser: every room waiting for a second player.
    fn join(&mut self, th: &Theme) {
        let (w, h) = (screen_width(), screen_height());
        let k = ui_k();
        if net::state() == NetState::Closed && self.time - self.connected_at > 3.0 {
            self.connected_at = self.time;
            net::connect();
        }
        if net::state() == NetState::Open && self.time - self.asked_rooms > 2.0 {
            self.asked_rooms = self.time;
            net::send(&ClientMsg::ListRooms);
        }
        text_c("Open games", w / 2.0, h * 0.09, 38.0 * k, th.text);
        let pw = (w * 0.95).min(760.0 * k);
        let x = (w - pw) / 2.0;
        let rh = (h * 0.1).clamp(52.0, 76.0 * k);
        let bh = (h * 0.08).clamp(44.0, 60.0 * k);
        let fit = (((h - h * 0.16 - bh - 24.0) / (rh + 8.0)) as usize).max(1);
        let mut join = None;
        if self.rooms.is_empty() {
            let msg = if net::state() == NetState::Open { "No games waiting. Host one, or hang on..." } else { "Connecting to the server..." };
            text_c(msg, w / 2.0, h * 0.42, 22.0 * k, th.dim);
        }
        for (i, room) in self.rooms.iter().take(fit).enumerate() {
            let y = h * 0.16 + i as f32 * (rh + 8.0);
            panel(x, y, pw, rh, 12.0);
            let r = room.rules;
            text_l(&format!("{}  {}", r.mode.name(), room.code), x + 14.0, y + rh * 0.32, (rh * 0.34).min(24.0 * k), WHITE);
            let mut tags = vec![format!("{0}x{0}", r.board), if r.realtime { "real time".into() } else { "turns".into() }];
            if r.mode == Mode::Arena {
                tags.insert(0, format!("{}/{} captains", room.joined, r.players));
                if r.teams > 0 {
                    tags.push(format!("{} teams", r.teams));
                }
                if r.random_place {
                    tags.push("random deploy".into());
                }
            }
            if r.moving {
                tags.push("moving".into());
            }
            if r.specials {
                tags.push("specials".into());
            }
            if r.pings > 0 {
                tags.push("sonar".into());
            }
            if r.budget > 0 {
                tags.push(format!("{} pts", r.budget));
            }
            text_l(&tags.join(" · "), x + 14.0, y + rh * 0.72, (rh * 0.23).min(16.0 * k), th.dim);
            let b = Rect::new(x + pw - pw * 0.22 - 8.0, y + 8.0, pw * 0.22, rh - 16.0);
            if button(&self.inp, b, "Join", true, &Btn { fill: rgb(30, 130, 80), text: WHITE }, b.h * 0.5) {
                join = Some(room.code.clone());
            }
        }
        if button(&self.inp, Rect::new(x, h - bh - 14.0, pw * 0.32, bh), "Back", true, &Btn { fill: rgb(60, 70, 84), text: WHITE }, bh * 0.42) {
            net::close();
            self.scene = Scene::Menu;
        }
        if button(&self.inp, Rect::new(x + pw * 0.36, h - bh - 14.0, pw * 0.64, bh), "Host a room", true, &Btn { fill: rgb(48, 74, 110), text: WHITE }, bh * 0.42) {
            net::close();
            self.scene = Scene::ModePick { host: true };
        }
        if let Some(code) = join {
            self.audio.play(Sfx::Tap);
            net::send(&ClientMsg::JoinRoom { code });
            self.conn_active = true;
            self.connect_started = self.time;
            self.scene = Scene::Connecting;
        }
    }

    fn backgrounds(&mut self, th: &Theme) {
        let (w, h) = (screen_width(), screen_height());
        let k = ui_k();
        let m = 14.0 * k;
        text_c("Backgrounds", w / 2.0, h * 0.09, 42.0 * k, th.text);
        text_c(th.name, w / 2.0, h * 0.09 + 44.0 * k, 28.0 * k, th.accent);
        text_c(th.blurb, w / 2.0, h * 0.09 + 78.0 * k, 21.0 * k, th.dim);

        // board preview so you can judge legibility
        let s = (h * 0.34).min(w * 0.5);
        let br = BoardRect::new((w - s) / 2.0, h * 0.25, s);
        draw_grid(&br, th, "PREVIEW", false);
        draw_ship(ShipKind::Battleship, br.corner(Coord::new(1, 2)), br.cell, Orient::H, self.time as f32, 0b0100, false, 1.0);
        draw_ship(ShipKind::Destroyer, br.corner(Coord::new(6, 5)), br.cell, Orient::V, self.time as f32, 0, false, 1.0);
        draw_peg(br.center(Coord::new(3, 2)), br.cell, true, 10.0);
        draw_peg(br.center(Coord::new(7, 1)), br.cell, false, 10.0);
        draw_peg(br.center(Coord::new(2, 7)), br.cell, false, 10.0);

        let n = theme::COUNT;
        let cw = ((w - m * (n as f32 + 1.0)) / n as f32).min(190.0 * k);
        let ch = cw * 0.8;
        let total = cw * n as f32 + m * (n as f32 - 1.0);
        let y = h - ch - 90.0 * k;
        let mut pick = None;
        for i in 0..n {
            let t = theme::theme(i);
            let r = Rect::new((w - total) / 2.0 + i as f32 * (cw + m), y - if i == self.theme { 10.0 } else { 0.0 }, cw, ch);
            fill_round(r.x - 4.0, r.y - 4.0, r.w + 8.0, r.h + 8.0, 14.0, if i == self.theme { th.accent } else { Color::new(0.0, 0.0, 0.0, 0.5) });
            grad_v(r.x, r.y, r.w, r.h * 0.62, t.top, lerp_c(t.top, t.bottom, 0.6));
            grad_v(r.x, r.y + r.h * 0.62, r.w, r.h * 0.38, lerp_c(t.top, t.bottom, 0.6), t.bottom);
            draw_circle(r.x + r.w * 0.75, r.y + r.h * 0.25, r.h * 0.11, alpha(t.accent, 0.95));
            draw_rectangle(r.x, r.y + r.h * 0.74, r.w, r.h * 0.26, Color::new(0.0, 0.0, 0.0, 0.45));
            text_c(t.name, r.x + r.w / 2.0, r.y + r.h * 0.87, (cw * 0.115).max(14.0), WHITE);
            if self.inp.tapped_in(r) {
                pick = Some(i);
            }
        }
        if let Some(i) = pick {
            self.theme = i;
            net::store_set(net::KEY_THEME, i as i32);
            self.audio.play(Sfx::Tap);
            self.fx.sparkle(self.inp.pos, theme::theme(i).accent);
        }
        if button(&self.inp, Rect::new((w - 200.0 * k) / 2.0, h - 70.0 * k, 200.0 * k, 54.0 * k), "Done", true, &self.btn_style(th), 26.0 * k) {
            self.scene = Scene::Menu;
        }
    }

    // ------------------------------------------------------------- network

    fn on_packet(&mut self, pk: ServerPacket) {
        self.offset = pk.now as i64 - (self.time * 1000.0) as i64;
        let now = self.time;
        match pk.msg {
            ServerMsg::Rooms(list) => self.rooms = list,
            ServerMsg::EnemyFleet(kinds) => {
                if let Some(m) = self.m.as_mut() {
                    m.enemy_kinds = kinds;
                }
            }
            ServerMsg::Ping { by_you, center, radius, contacts, left, ready_at } => {
                if let Some(m) = self.m.as_mut() {
                    if by_you {
                        let n = contacts.len();
                        m.sonar = Some((contacts, center, radius, now));
                        m.pings_left = left;
                        m.ping_ready = ready_at;
                        let text = if n == 0 { "Sonar: nothing there".to_string() } else { format!("Sonar: {n} contacts!") };
                        m.banner = Some((text, now, rgb(120, 255, 220)));
                    } else {
                        m.swept = Some((center, radius, now));
                        m.banner = Some(("Enemy sonar sweep!".into(), now, rgb(255, 220, 120)));
                    }
                }
                self.audio.play(Sfx::Sonar);
            }
            ServerMsg::RoomJoined { code, rules, you } => {
                world3d::set_board(rules.board as i32);
                let mut m = Match::new(rules, code);
                m.you = you;
                m.zone = (rules.mode == Mode::Arena && !rules.random_place).then(|| rules.zone(you as usize));
                self.m = Some(m);
                if let Some(n) = self.fill_bots.take() {
                    for _ in 0..n {
                        net::send(&ClientMsg::AddBot);
                    }
                    net::send(&ClientMsg::StartGame);
                }
                self.scene = Scene::Match;
            }
            ServerMsg::Roster(list) => {
                let mut note = None;
                if let Some(m) = self.m.as_mut() {
                    for e in &list {
                        let was = m.roster.iter().find(|o| o.slot == e.slot).map_or(true, |o| o.alive);
                        if was && !e.alive && matches!(m.phase, Phase::Battle) {
                            note = Some(if e.slot == m.you { "You're out - watching the rest".to_string() } else { format!("{} is out!", m.name_of(e.slot)) });
                        }
                    }
                    m.roster = list;
                    m.opp_ready = m.roster.iter().filter(|e| e.ready).count() + 1 >= m.roster.len();
                    if let Some(t) = note {
                        m.banner = Some((t, now, rgb(255, 200, 120)));
                    }
                }
            }
            ServerMsg::Allies(list) => {
                if let Some(m) = self.m.as_mut() {
                    m.allies = list;
                }
            }
            ServerMsg::ArenaTurn { who, deadline } => {
                if let Some(m) = self.m.as_mut() {
                    m.turn_who = Some(who);
                    m.deadline = deadline;
                    m.my_turn = who == m.you;
                    m.busy = false;
                    if m.my_turn {
                        m.ping_ready = 0;
                        self.audio.play(Sfx::Ready);
                    }
                }
            }
            ServerMsg::PlayerLeft { slot } => {
                if let Some(m) = self.m.as_mut() {
                    let who = m.name_of(slot);
                    m.banner = Some((format!("{who} left the battle"), now, rgb(255, 220, 120)));
                }
            }
            ServerMsg::ArenaShot { shot, by, ship, targets, launched_at, impact_at } => {
                let dur = (impact_at.saturating_sub(launched_at)) as f32 / 1000.0;
                let mut mine = false;
                if let Some(m) = self.m.as_mut() {
                    mine = by == m.you;
                    for (i, t) in targets.iter().enumerate() {
                        m.projs.push(Proj {
                            shot,
                            by_you: mine,
                            side: Side::Enemy,
                            ship,
                            target: *t,
                            born: now,
                            delay: i as f32 * 0.06,
                            dur: (dur - 0.05).max(0.3),
                            sky_x: gen_range(-0.25, 0.25),
                            last_smoke: 0.0,
                        });
                    }
                    if mine {
                        if let (Some(sid), Some(t)) = (ship, targets.first()) {
                            if m.rules.realtime {
                                m.gun_orders.insert(sid, (*t, now));
                            } else {
                                for v in m.fleet.iter().filter(|v| !v.is_sunk()) {
                                    m.gun_orders.insert(v.id, (*t, now));
                                }
                            }
                        }
                        m.busy = !m.rules.realtime;
                    }
                }
                self.audio.play(if mine { Sfx::Launch } else { Sfx::Whistle });
            }
            ServerMsg::ArenaResolved { shot, by, cells, sunk } => self.on_arena_resolved(shot, by, cells, sunk),
            ServerMsg::Phase(p) => {
                self.zoom = 1.0;
                self.pan = Vec2::ZERO;
                if let Some(m) = self.m.as_mut() {
                    m.phase = p;
                    if p == Phase::Battle {
                        m.battle_began = now;
                        m.banner = Some(("BATTLE STATIONS!".into(), now, rgb(255, 200, 60)));
                        self.audio.play(Sfx::Ready);
                    }
                }
            }
            ServerMsg::OpponentReady => {
                if let Some(m) = self.m.as_mut() {
                    m.opp_ready = true;
                }
            }
            ServerMsg::OpponentMoved => {
                if let Some(m) = self.m.as_mut() {
                    m.banner = Some(("Enemy repositioned a ship!".into(), now, rgb(255, 220, 120)));
                }
            }
            ServerMsg::OpponentLeft => {
                if let Some(m) = self.m.as_mut() {
                    m.opp_left = true;
                    m.won = Some(true);
                    m.over_at.get_or_insert(now);
                    m.banner = Some(("Opponent left the battle".into(), now, rgb(255, 220, 120)));
                }
            }
            ServerMsg::Fleet(v) => {
                if let Some(m) = self.m.as_mut() {
                    m.fleet = v;
                    let ok = m.sel.and_then(|i| m.fleet.get(i as usize)).map(|s| !s.is_sunk()).unwrap_or(false);
                    if !ok {
                        m.sel = m.fleet.iter().find(|s| !s.is_sunk()).map(|s| s.id);
                    }
                }
            }
            ServerMsg::Turn { yours } => {
                if let Some(m) = self.m.as_mut() {
                    m.my_turn = yours;
                    m.busy = false;
                    if yours && !m.rules.realtime {
                        m.ping_ready = 0;
                    }
                    if yours {
                        self.audio.play(Sfx::Ready);
                    }
                }
            }
            ServerMsg::ShotLaunched { shot, by_you, ship, targets, launched_at, impact_at } => {
                let dur = (impact_at.saturating_sub(launched_at)) as f32 / 1000.0;
                if let Some(m) = self.m.as_mut() {
                    for (i, t) in targets.iter().enumerate() {
                        m.projs.push(Proj {
                            shot,
                            by_you,
                            side: if by_you { Side::Enemy } else { Side::Own },
                            ship,
                            target: *t,
                            born: now,
                            delay: i as f32 * 0.06,
                            dur: (dur - 0.05).max(0.3),
                            sky_x: gen_range(-0.25, 0.25),
                            last_smoke: 0.0,
                        });
                    }
                    if by_you {
                        // in turn-based play the whole fleet trains on the target; in real time
                        // only the ship that fired does
                        if let (Some(s), Some(t)) = (ship, targets.first()) {
                            if m.rules.realtime {
                                m.gun_orders.insert(s, (*t, now));
                            } else {
                                for v in m.fleet.iter().filter(|v| !v.is_sunk()) {
                                    m.gun_orders.insert(v.id, (*t, now));
                                }
                            }
                        }
                        m.busy = !m.rules.realtime;
                    }
                }
                self.audio.play(if by_you { Sfx::Launch } else { Sfx::Whistle });
                if by_you {
                    self.audio.play(Sfx::Whistle);
                }
            }
            ServerMsg::ShotResolved { shot, by_you, cells, sunk } => self.on_resolved(shot, by_you, cells, sunk),
            ServerMsg::GameOver { you_won, enemy } => {
                if let Some(m) = self.m.as_mut() {
                    m.won = Some(you_won);
                    m.over_at.get_or_insert(now);
                    m.enemy_reveal = enemy;
                    m.busy = false;
                    m.banner = Some((if you_won { "VICTORY!" } else { "DEFEAT" }.into(), now, if you_won { rgb(120, 255, 160) } else { rgb(255, 110, 100) }));
                }
                self.audio.play(if you_won { Sfx::Win } else { Sfx::Lose });
            }
            ServerMsg::Error { message } => {
                if let Some(m) = self.m.as_mut() {
                    m.busy = false;
                }
                if self.scene == Scene::Connecting {
                    net::close();
                    self.conn_active = false;
                    self.scene = Scene::Menu;
                }
                self.toast(&message);
            }
        }
    }

    fn on_resolved(&mut self, shot: u32, by_you: bool, cells: Vec<battleship_core::CellResult>, sunk: Vec<ShipReveal>) {
        let lay = self.layout();
        let now = self.time;
        let Some(m) = self.m.as_mut() else { return };
        m.projs.retain(|p| p.shot != shot);
        let side = if by_you { Side::Enemy } else { Side::Own };
        let mut any_hit = false;
        for c in &cells {
            let fnorm = lay.cam.frame(side).n;
            let wc = lay.cam.cell_center(side, c.coord) + fnorm * 0.2;
            let (pos, cell) = (lay.cam.project(wc), lay.cam.cell_px(wc));
            let marks = if by_you { &mut m.enemy_marks } else { &mut m.own_marks };
            marks.insert(c.coord, Mark { hit: c.hit, born: now });
            if by_you {
                m.your_shots.push(c.hit);
            } else {
                m.their_shots.push(c.hit);
            }
            if c.hit {
                any_hit = true;
                if self.realistic {
                    self.fx3.explode_hit(wc, fnorm);
                } else {
                    self.fx.explosion(pos, cell);
                }
            } else if self.realistic {
                self.fx3.explode_miss(wc - fnorm * if self.console { 0.04 } else { 0.2 }, fnorm, true);
            } else {
                self.fx.splash(pos, cell);
            }
        }
        if any_hit {
            m.shake = if by_you { 0.6 } else { 1.0 };
            self.audio.play(Sfx::Boom);
        } else {
            self.audio.play(Sfx::Splash);
        }
        self.audio.play(Sfx::Peg);
        for s in &sunk {
            m.sunk_at.insert((by_you, s.id), now);
            // magazines going up along the hull, then the sea closing over
            for (i, c) in s.cells().into_iter().enumerate() {
                let n = lay.cam.frame(side).n;
                let at = lay.cam.cell_center(side, c) + n * 0.25;
                if self.realistic {
                    self.fx3.blasts.push(fx::Blast { pos: at, n, age: -0.3 - i as f32 * 0.38, life: 2.4, seed: i as f32 * 3.7 + s.id as f32, water: false });
                    self.fx3.blasts.push(fx::Blast { pos: at, n, age: -2.4 - i as f32 * 0.3, life: 1.6, seed: i as f32 * 5.1, water: true });
                }
            }
            if by_you {
                m.enemy_sunk.push(*s);
                m.banner = Some((format!("Enemy {} sunk!", s.kind.name()), now, rgb(120, 255, 160)));
            } else {
                m.banner = Some((format!("Your {} was sunk!", s.kind.name()), now, rgb(255, 110, 100)));
            }
            self.audio.play(Sfx::Sink);
        }
        if sunk.is_empty() && any_hit {
            m.banner = Some((if by_you { "DIRECT HIT!" } else { "We've been hit!" }.into(), now, if by_you { rgb(255, 200, 60) } else { rgb(255, 130, 100) }));
        } else if sunk.is_empty() {
            m.banner = Some((if by_you { "Splash... miss" } else { "They missed!" }.into(), now, rgb(190, 225, 255)));
        }
    }

    /// An arena bomb has landed. Everyone sees every splash on the shared sea; the victim feels it too.
    fn on_arena_resolved(&mut self, shot: u32, by: u8, cells: Vec<ArenaCell>, sunk: Vec<ShipReveal>) {
        let lay = self.layout();
        let now = self.time;
        let Some(m) = self.m.as_mut() else { return };
        let you = m.you;
        let by_you = by == you;
        m.projs.retain(|p| p.shot != shot);
        let (mut any_hit, mut hit_me) = (false, false);
        for c in &cells {
            let fnorm = lay.cam.frame(Side::Enemy).n;
            let wc = lay.cam.cell_center(Side::Enemy, c.coord) + fnorm * 0.2;
            let (pos, cell) = (lay.cam.project(wc), lay.cam.cell_px(wc));
            m.enemy_marks.insert(c.coord, Mark { hit: c.hit, born: now });
            if let Some(v) = c.victim {
                m.victim_at.insert(c.coord, v);
            }
            if by_you {
                m.your_shots.push(c.hit);
            }
            if c.hit {
                any_hit = true;
                if self.realistic {
                    self.fx3.explode_hit(wc, fnorm);
                } else {
                    self.fx.explosion(pos, cell);
                }
            } else if self.realistic {
                self.fx3.explode_miss(wc - fnorm * if self.console { 0.04 } else { 0.2 }, fnorm, true);
            } else {
                self.fx.splash(pos, cell);
            }
            if c.victim == Some(you) {
                hit_me = true;
                m.their_shots.push(true);
                let on = lay.cam.frame(Side::Own).n;
                let at = lay.cam.cell_center(Side::Own, c.coord) + on * 0.2;
                m.own_marks.insert(c.coord, Mark { hit: true, born: now });
                if self.realistic {
                    self.fx3.explode_hit(at, on);
                } else {
                    self.fx.explosion(lay.cam.project(at), lay.cam.cell_px(at));
                }
            }
        }
        if any_hit {
            m.shake = if hit_me { 1.0 } else if by_you { 0.6 } else { 0.35 };
            self.audio.play(Sfx::Boom);
        } else {
            self.audio.play(Sfx::Splash);
        }
        self.audio.play(Sfx::Peg);
        for s in &sunk {
            let (owner, local) = (s.id / 8, s.id % 8);
            let mine = owner == you;
            let side = if mine { Side::Own } else { Side::Enemy };
            m.sunk_at.insert((!mine, if mine { local } else { s.id }), now);
            for (i, c) in s.cells().into_iter().enumerate() {
                let n = lay.cam.frame(side).n;
                let at = lay.cam.cell_center(side, c) + n * 0.25;
                if self.realistic {
                    self.fx3.blasts.push(fx::Blast { pos: at, n, age: -0.3 - i as f32 * 0.38, life: 2.4, seed: i as f32 * 3.7 + s.id as f32, water: false });
                    self.fx3.blasts.push(fx::Blast { pos: at, n, age: -2.4 - i as f32 * 0.3, life: 1.6, seed: i as f32 * 5.1, water: true });
                }
            }
            if mine {
                m.banner = Some((format!("Your {} was sunk!", s.kind.name()), now, rgb(255, 110, 100)));
            } else {
                m.enemy_sunk.push(*s);
                let who = m.name_of(owner);
                let text = if by_you { format!("{who}'s {} sunk!", s.kind.name()) } else { format!("{who} lost a {}", s.kind.name()) };
                m.banner = Some((text, now, if by_you { rgb(120, 255, 160) } else { rgb(255, 220, 150) }));
            }
            self.audio.play(Sfx::Sink);
        }
        if sunk.is_empty() {
            if hit_me {
                let who = m.name_of(by);
                m.banner = Some((if by_you { "Friendly fire!".to_string() } else { format!("{who} hit us!") }, now, rgb(255, 130, 100)));
            } else if by_you {
                m.banner = Some((if any_hit { "DIRECT HIT!" } else { "Splash... miss" }.into(), now, if any_hit { rgb(255, 200, 60) } else { rgb(190, 225, 255) }));
            }
        }
    }

    // --------------------------------------------------------------- match

    fn layout(&self) -> Layout {
        let (w, h) = (screen_width(), screen_height());
        let portrait = h > w * 1.05;
        let m = (w.min(h) * 0.02).max(8.0);
        let top_h = (h * 0.07).clamp(40.0, 60.0);
        // landscape uses a single-row bar, which hands the height back to the scene
        let hud_h = if portrait { (h * 0.15).clamp(120.0, 170.0) } else { (h * 0.115).clamp(66.0, 126.0) };
        let hud = Rect::new(m, h - hud_h, w - 2.0 * m, hud_h - m);
        // the see-through top bar may overlap the far edge of the scene
        let over = if portrait { top_h } else { top_h * 0.72 };
        let area = Rect::new(0.0, over, w, h - hud_h - over);
        // together with the roomier area this draws everything about 30% larger
        // single boards can come closer than the two-board view without losing squares off the edge
        let near = if self.view == View::Overview {
            if !self.console { 1.04 } else if portrait { 1.05 } else { 1.13 }
        } else if portrait {
            1.08
        } else {
            1.2
        };
        let yaw = (self.time as f32 * 0.25).sin() * 0.00875;
        let b = Cam::fit(self.view, area, w, h, portrait, yaw, 0.0, self.console);
        let u = ((self.time - self.view_t0) / 0.8).clamp(0.0, 1.0) as f32;
        let cam = if u >= 1.0 {
            b
        } else {
            let a = Cam::fit(self.view_prev, area, w, h, portrait, yaw, 0.0, self.console);
            Cam::lerp(&a, &b, u * u * (3.0 - 2.0 * u))
        };
        let cam = cam.zoomed(self.zoom * near, self.pan).orbited(self.yaw, self.pitch_off);
        Layout { cam: cam.shaken(self.shake_off), hud, top_h }
    }

    fn ship_center_on_own(cam: &Cam, v: &ShipView) -> Vec3 {
        let cells = v.cells();
        let mut c = Vec3::ZERO;
        for x in &cells {
            c += cam.cell_center(Side::Own, *x);
        }
        c / cells.len() as f32
    }

    fn bomb_at(p: &Proj, fleet: &[ShipView], cam: &Cam, u: f32) -> Vec3 {
        let side = p.side;
        let end = cam.cell_center(side, p.target) + cam.frame(side).n * 0.15;
        let (start, hmax) = if p.by_you {
            let s = p
                .ship
                .and_then(|i| fleet.get(i as usize))
                .map(|v| Self::ship_center_on_own(cam, v))
                .unwrap_or(cam.cell_center(Side::Own, Coord::new(5, 5)));
            let s = s + vec3(0.0, 0.8, 0.0);
            (s, 5.0 + (end - s).length() * 0.35)
        } else {
            (end + vec3(p.sky_x * 40.0, 26.0, -22.0), 2.0)
        };
        let g = start.lerp(end, u);
        g + vec3(0.0, 4.0 * u * (1.0 - u) * hmax, 0.0)
    }

    /// Position, heading and progress of a bomb, or None while it is still queued.
    fn bomb_state(p: &Proj, fleet: &[ShipView], cam: &Cam, now: f64) -> Option<(Vec3, Vec3, f32)> {
        // your guns take a moment to train; the shell still lands when the server says
        let train = if p.by_you && p.ship.is_some() { (p.dur * 0.3).min(GUN_TRAIN) } else { 0.0 };
        let age = (now - p.born) as f32 - p.delay - train;
        if age < 0.0 {
            return None;
        }
        let u = (age / (p.dur - train).max(0.1)).clamp(0.0, 1.0);
        let pos = Self::bomb_at(p, fleet, cam, u);
        let dir = Self::bomb_at(p, fleet, cam, (u + 0.01).min(1.0)) - Self::bomb_at(p, fleet, cam, (u - 0.01).max(0.0));
        Some((pos, dir, u))
    }

    /// Swings each needle toward its reading like a sprung movement.
    fn update_gauges(&mut self, dt: f32) {
        let Some(m) = self.m.as_ref() else { return };
        let enemy_hits = m.enemy_marks.values().filter(|k| k.hit).count();
        let own_damage: u32 = m.fleet.iter().map(|v| v.damage.count_ones()).sum();
        let shots = m.enemy_marks.len();
        let ready = if m.rules.realtime {
            let now = self.srv_now();
            m.sel.and_then(|i| m.fleet.get(i as usize)).map_or(0.0, |v| {
                let wait = v.fire_ready.saturating_sub(now) as f32;
                1.0 - (wait / v.kind.weapon().cooldown_ms() as f32).clamp(0.0, 1.0)
            })
        } else if m.my_turn && !m.busy {
            1.0
        } else {
            0.12
        };
        let target = [
            m.enemy_hull(),
            1.0 - own_damage as f32 / m.kinds.iter().map(|k| k.len() as f32).sum::<f32>().max(1.0),
            if shots == 0 { 0.0 } else { enemy_hits as f32 / shots as f32 },
            ready,
        ];
        let dt = dt.min(0.04);
        for i in 0..4 {
            self.needle_speed[i] += ((target[i] - self.gauges[i]) * 38.0 - self.needle_speed[i] * 7.5) * dt;
            self.gauges[i] += self.needle_speed[i] * dt;
        }
    }

    fn telemetry(&self) -> console::Telemetry {
        let Some(m) = self.m.as_ref() else { return console::Telemetry::default() };
        console::Telemetry {
            shots: m.enemy_marks.iter().map(|(c, k)| (*c, k.hit)).collect(),
            aim: m.reticle,
            fleet: m.kinds.clone(),
            incoming: m.projs.iter().filter(|p| !p.by_you).map(|p| ((self.time - p.born) as f32 - p.delay) / p.dur.max(0.1)).find(|u| (0.0..1.0).contains(u)),
            gauges: self.gauges,
        }
    }

    fn update_match_fx(&mut self, dt: f32) {
        let lay = self.layout();
        let now = self.time;
        let Some(m) = self.m.as_mut() else { return };
        let mut puffs = vec![];
        let mut trails = vec![];
        for p in m.projs.iter_mut() {
            if let Some((pos, dir, _)) = Self::bomb_state(p, &m.fleet, &lay.cam, now) {
                if now - p.last_smoke > 0.03 {
                    p.last_smoke = now;
                    puffs.push((lay.cam.project(pos), lay.cam.cell_px(pos)));
                    trails.push((pos, dir));
                }
            }
        }
        m.projs.retain(|p| now - p.born < (p.dur + 4.0) as f64);
        if self.realistic {
            for (pos, dir) in trails {
                self.fx3.trail(pos, dir);
            }
            return;
        }
        for (p, cell) in puffs {
            self.fx.smoke(p, cell * 0.5);
        }
        // sparks off wounded ships
        for v in &m.fleet {
            for i in 0..v.kind.len() {
                if v.damage & (1 << i) != 0 && gen_range(0.0, 1.0) < dt * 2.0 {
                    let wc = lay.cam.cell_center(Side::Own, v.cells()[i as usize]) + vec3(0.0, 0.5, 0.0);
                    self.fx.ember(lay.cam.project(wc), lay.cam.cell_px(wc));
                }
            }
        }
        for s in &m.enemy_sunk {
            for c in s.cells() {
                if gen_range(0.0, 1.0) < dt * 0.8 {
                    let wc = lay.cam.cell_center(Side::Enemy, c) + vec3(0.0, 0.4, 0.0);
                    self.fx.ember(lay.cam.project(wc), lay.cam.cell_px(wc));
                }
            }
        }
    }

    /// Wheel / pinch zoom, right- or middle-drag pan, and PAN-mode drag.
    fn camera_input(&mut self, area: Rect, cam: &Cam) {
        let inp = self.inp;
        let mut zoom = self.zoom;
        let mut pan = self.pan;
        let unit = cam.unit_per_px();
        let sp = cam.pitch_sin();
        self.multi_touch = false;
        if area.contains(inp.pos) {
            let (_, wy) = mouse_wheel();
            if wy != 0.0 {
                zoom *= 1.0 + wy.signum() * 0.12;
            }
        }
        // screen directions on the water plane, so panning follows the orbit
        let fwd3 = cam.target - cam.pos;
        let f2 = vec2(fwd3.x, fwd3.z).normalize_or_zero();
        let r2 = vec2(-f2.y, f2.x);
        let screen_pan = |dx: f32, dy: f32| r2 * (-dx * unit) + f2 * (dy * unit / sp);
        let ts = screen_touches();
        if ts.len() >= 2 {
            self.multi_touch = true;
            let (a, b) = (ts[0].position, ts[1].position);
            let dist = a.distance(b).max(1.0);
            let mid = (a + b) * 0.5;
            if let Some((d0, m0)) = self.last_pinch {
                zoom *= dist / d0;
                let dm = mid - m0;
                pan += screen_pan(dm.x, dm.y);
            }
            self.last_pinch = Some((dist, mid));
        } else {
            self.last_pinch = None;
        }
        let d = inp.pos - self.prev_pos;
        // right-drag orbits the camera, middle-drag pans
        let rmb = is_mouse_button_down(MouseButton::Right);
        let mmb = is_mouse_button_down(MouseButton::Middle);
        if rmb && !self.multi_touch {
            self.yaw -= d.x * 0.006;
            self.pitch_off = (self.pitch_off + d.y * 0.005).clamp(-0.9, 0.7);
        }
        if mmb && !self.multi_touch {
            pan += screen_pan(d.x, d.y);
        }
        // WASD slides the view across the board
        let dt = get_frame_time().min(0.05);
        let speed = 9.0 * dt / zoom.max(0.7);
        let mut mv = Vec2::ZERO;
        if is_key_down(KeyCode::W) {
            mv += f2;
        }
        if is_key_down(KeyCode::S) {
            mv -= f2;
        }
        if is_key_down(KeyCode::D) {
            mv += r2;
        }
        if is_key_down(KeyCode::A) {
            mv -= r2;
        }
        pan += mv * speed;
        self.prev_pos = inp.pos;
        self.zoom = zoom.clamp(0.7, 4.0);
        self.pan = pan.clamp(Vec2::splat(-16.0), Vec2::splat(16.0));
    }

    /// + / - / PAN / RST buttons, right-aligned at `x_right`.
    fn view_controls(&mut self, x_right: f32, y: f32, bs: f32) {
        let inp = self.inp;
        let gap = 6.0;
        let widths = [bs, bs, bs * 1.7];
        let total: f32 = widths.iter().sum::<f32>() + gap * 2.0;
        let mut x = x_right - total;
        self.ctrl_rect = Rect::new(x - 4.0, y - 4.0, total + 8.0, bs + 8.0);
        for (i, wd) in widths.iter().enumerate() {
            let r = Rect::new(x, y, *wd, bs);
            let label = ["+", "-", "RST"][i];
            if button(&inp, r, label, true, &Btn { fill: rgb(40, 100, 150), text: WHITE }, bs * if i < 2 { 0.6 } else { 0.38 }) {
                match i {
                    0 => self.zoom = (self.zoom * 1.3).min(4.0),
                    1 => self.zoom = (self.zoom / 1.3).max(0.7),
                    _ => {
                        self.zoom = 1.0;
                        self.pan = Vec2::ZERO;
                        self.yaw = 0.0;
                        self.pitch_off = 0.0;
                    }
                }
            }
            x += wd + gap;
        }
    }

    /// Current value of settings row `i`, as the button should read.
    fn setting_label(&self, i: usize) -> String {
        let on = |b: bool, t: &str, f: &str| if b { t.to_string() } else { f.to_string() };
        match i {
            0 => on(self.console, "Console", "Open sea"),
            1 => on(self.audio.enabled, "On", "Off"),
            2 => on(self.grid, "On", "Off"),
            3 => on(self.realistic, "Realistic", "Comic"),
            4 => on(self.direct, "On", "Off"),
            5 => on(self.queueing, "On", "Off"),
            6 => on(self.detail, "High", "Low"),
            7 => scheme::name().to_string(),
            8 => scheme::SHIP_SKINS[scheme::ship()].to_string(),
            _ => self.view.label().to_string(),
        }
    }

    /// The small in-game menu: Resume, Display, Sound & Controls, Leave. Escape (or the menu
    /// button) opens it; Escape steps back one page. Drawn over whatever the match is showing.
    ///
    /// Pages in `self.pause`: 1 menu, 2 leave?, 3 display, 4 sound and controls.
    fn pause_overlay(&mut self, th: &Theme, phase: Phase) {
        if self.pause == 0 || self.m.is_none() || self.settings_open {
            return;
        }
        let (w, h) = (screen_width(), screen_height());
        let k = ui_k();
        let inp = self.inp;
        let over = matches!(phase, Phase::Over { .. });
        let waiting = phase == Phase::Waiting;
        let live = self.m.as_ref().is_some_and(|m| m.rules.realtime || m.arena());
        draw_rectangle(0.0, 0.0, w, h, Color::new(0.0, 0.02, 0.06, 0.66));
        let pw = (w * 0.9).min(440.0 * k);
        let bh = (h * 0.07).clamp(40.0, 54.0 * k);
        let g = bh * 0.2;
        let neutral = Btn { fill: rgb(48, 74, 110), text: WHITE };
        let page = self.pause;
        let mut next = page;
        let mut leave = false;
        let mut flip: Option<usize> = None;
        let mut cycle = false;

        // title row with a close button in the corner
        let title = match page {
            3 => "DISPLAY",
            4 => "SOUND & CONTROLS",
            2 => "LEAVE?",
            _ => "MENU",
        };
        let rows_n = match page {
            1 => 4,
            3 => 7,
            4 => 3,
            _ => 0,
        };
        let ph = match page {
            2 => bh * 1.2 + g * 3.0 + 116.0 * k,
            _ => 58.0 * k + (rows_n as f32 + if page == 1 { 0.0 } else { 1.0 }) * (bh + g) + g * 2.0,
        };
        let (x, y) = ((w - pw) / 2.0, ((h - ph) / 2.0).max(8.0));
        panel(x, y, pw, ph, 18.0);
        text_c(title, w / 2.0, y + 30.0 * k, 26.0 * k, th.text);
        let xs = 34.0 * k;
        let xr = Rect::new(x + pw - xs - 10.0, y + 12.0 * k, xs, xs);
        if button(&inp, xr, "x", true, &Btn { fill: rgb(70, 80, 96), text: WHITE }, xs * 0.55) {
            next = 0;
        }
        let top = y + 56.0 * k;
        let rect = |i: f32| Rect::new(x + g * 1.5, top + g + i * (bh + g), pw - g * 3.0, bh);

        match page {
            1 => {
                if button(&inp, rect(0.0), "Resume", true, &Btn { fill: rgb(30, 140, 80), text: WHITE }, bh * 0.42) {
                    next = 0;
                }
                if button(&inp, rect(1.0), "Display", true, &neutral, bh * 0.4) {
                    next = 3;
                }
                if button(&inp, rect(2.0), "Sound & Controls", true, &neutral, bh * 0.4) {
                    next = 4;
                }
                let name = if over || waiting { "Leave" } else { "Leave battle" };
                if button(&inp, rect(3.0), name, true, &Btn { fill: rgb(150, 56, 46), text: WHITE }, bh * 0.42) {
                    if over || waiting {
                        leave = true;
                    } else {
                        next = 2;
                    }
                }
                if live && !over && !waiting {
                    text_c("The battle goes on while this is open", w / 2.0, y + ph + 20.0 * k, 17.0 * k, alpha(th.dim, 0.95));
                }
            }
            3 | 4 => {
                // (label, settings index; 9 is the camera view)
                let list: &[(&str, usize)] = if page == 3 {
                    &[("Board", 0), ("View", 9), ("Graphics", 6), ("Grid lines", 2), ("Missiles", 3), ("Board skin", 7), ("Ship skin", 8)]
                } else {
                    &[("Sound", 1), ("Direct fire", 4), ("Shot queue", 5)]
                };
                for (n, (name, idx)) in list.iter().enumerate() {
                    let r = rect(n as f32);
                    text_l(name, r.x + 6.0, r.y + r.h * 0.5, (bh * 0.4).min(21.0 * k), th.text);
                    let br = Rect::new(r.x + r.w * 0.42, r.y, r.w * 0.58, r.h);
                    let label = self.setting_label(*idx);
                    let toggle = !matches!(idx, 7 | 8 | 9);
                    let on = match idx {
                        0 => self.console,
                        1 => self.audio.enabled,
                        2 => self.grid,
                        3 => self.realistic,
                        4 => self.direct,
                        5 => self.queueing,
                        6 => self.detail,
                        _ => true,
                    };
                    let fill = if toggle && !on { rgb(90, 96, 108) } else if toggle { rgb(30, 130, 90) } else { rgb(48, 74, 110) };
                    if button(&inp, br, &label, true, &Btn { fill, text: WHITE }, bh * 0.38) {
                        if *idx == 9 {
                            cycle = true;
                        } else {
                            flip = Some(*idx);
                        }
                    }
                }
                if button(&inp, rect(list.len() as f32), "Back", true, &Btn { fill: rgb(60, 70, 84), text: WHITE }, bh * 0.4) {
                    next = 1;
                }
            }
            _ => {
                let arena = self.m.as_ref().is_some_and(|m| m.arena());
                let warn = if phase == Phase::Battle && arena { "Your fleet is lost and the others carry on." } else if phase == Phase::Battle { "You forfeit this match." } else { "Your deployment will be lost." };
                wrap_text(warn, x + pw * 0.08, y + 74.0 * k, pw * 0.84, 19.0 * k, alpha(th.dim, 0.95));
                let by = y + ph - bh * 1.2 - g * 1.5;
                let bw = (pw - g * 4.5) / 2.0;
                if button(&inp, Rect::new(x + g * 1.5, by, bw, bh * 1.2), "Stay", true, &Btn { fill: rgb(30, 140, 80), text: WHITE }, bh * 0.45) {
                    next = 0;
                }
                if button(&inp, Rect::new(x + g * 3.0 + bw, by, bw, bh * 1.2), "Leave", true, &Btn { fill: rgb(150, 56, 46), text: WHITE }, bh * 0.45) {
                    leave = true;
                }
            }
        }
        self.pause = next;
        if let Some(i) = flip {
            self.toggle_setting(i);
        }
        if cycle {
            self.view_prev = self.view;
            self.view = self.view.next();
            self.view_t0 = self.time;
        }
        if leave {
            self.pause = 0;
            self.leave_match();
        }
    }

    fn leave_match(&mut self) {
        net::send(&ClientMsg::Leave);
        net::close();
        self.conn_active = false;
        self.m = None;
        self.scene = Scene::Menu;
    }

    fn match_scene(&mut self, th: &Theme) {
        let phase = match self.m.as_ref() {
            Some(m) => m.phase,
            None => {
                self.scene = Scene::Menu;
                return;
            }
        };
        if is_key_pressed(KeyCode::Escape) && !self.settings_open {
            // opens the menu; inside it, steps back a page and finally closes it
            self.pause = match self.pause {
                0 => 1,
                3 | 4 | 2 => 1,
                _ => 0,
            };
        }
        let real = self.inp;
        if self.pause != 0 {
            self.inp = Input::default();
        }
        match phase {
            Phase::Waiting if self.m.as_ref().is_some_and(|m| m.arena()) => self.lobby(th),
            Phase::Waiting => self.waiting(th),
            Phase::Placement => self.placement(th),
            Phase::Battle | Phase::Over { .. } => self.battle(th),
        }
        self.inp = real;
        self.pause_overlay(th, phase);
    }

    /// An arena before the battle: who is aboard, which side, and the host's Start button.
    fn lobby(&mut self, th: &Theme) {
        let (w, h) = (screen_width(), screen_height());
        let k = ui_k();
        let inp = self.inp;
        let mut leave = false;
        let mut send: Option<ClientMsg> = None;
        let Some(m) = self.m.as_ref() else { return };
        let host = m.roster.iter().any(|e| e.slot == m.you && e.host);
        let teams = m.rules.teams;
        let seats = m.rules.players as usize;
        text_c(&format!("Arena room  {}", m.code), w / 2.0, h * 0.075, 34.0 * k, th.text);
        text_c("Share the code, or wait for captains in the server browser", w / 2.0, h * 0.075 + 28.0 * k, 18.0 * k, th.dim);
        let pw = (w * 0.94).min(640.0 * k);
        let x = (w - pw) / 2.0;
        let rh = ((h * 0.56) / seats as f32).clamp(28.0, 52.0 * k);
        let top = h * 0.16;
        for i in 0..seats {
            let y = top + i as f32 * (rh + 5.0);
            panel(x, y, pw, rh, 10.0);
            match m.roster.iter().find(|e| e.slot as usize == i) {
                Some(e) => {
                    draw_circle(x + rh * 0.5, y + rh * 0.5, rh * 0.22, slot_col(i));
                    let me = e.slot == m.you;
                    let who = if me { "You".to_string() } else { m.name_of(e.slot) };
                    let tag = if e.host { "  (host)" } else { "" };
                    text_l(&format!("{who}{tag}"), x + rh * 0.95, y + rh * 0.5, (rh * 0.42).min(22.0 * k), if me { rgb(255, 230, 150) } else { WHITE });
                    if teams > 0 {
                        let r = Rect::new(x + pw - rh * 2.4, y + rh * 0.15, rh * 2.25, rh * 0.7);
                        fill_round(r.x, r.y, r.w, r.h, 8.0, team_col(e.team));
                        text_c(&format!("TEAM {}", (b'A' + e.team) as char), r.x + r.w / 2.0, r.y + r.h / 2.0, (r.h * 0.5).min(18.0 * k), WHITE);
                    }
                }
                None => text_l("open seat", x + rh * 0.95, y + rh * 0.5, (rh * 0.4).min(20.0 * k), alpha(th.dim, 0.8)),
            }
        }
        let bh = (h * 0.075).clamp(44.0, 58.0 * k);
        let by = top + seats as f32 * (rh + 5.0) + 10.0;
        let g = 10.0;
        let bw = (pw - g * 2.0) / 3.0;
        let mine = m.roster.iter().find(|e| e.slot == m.you).map(|e| e.team).unwrap_or(0);
        let neutral = Btn { fill: rgb(48, 74, 110), text: WHITE };
        if teams > 0 && button(&inp, Rect::new(x, by, bw, bh), &format!("Team {}", (b'A' + mine) as char), true, &neutral, bh * 0.4) {
            send = Some(ClientMsg::SetTeam { team: (mine + 1) % teams });
        }
        let ready = m.roster.len() >= 2 && (teams == 0 || m.roster.iter().map(|e| e.team).collect::<std::collections::HashSet<_>>().len() >= 2);
        if host {
            if button(&inp, Rect::new(x + bw + g, by, bw, bh), "Add bot", m.roster.len() < seats, &neutral, bh * 0.4) {
                send = Some(ClientMsg::AddBot);
            }
            if button(&inp, Rect::new(x + 2.0 * (bw + g), by, bw, bh), "START", ready, &Btn { fill: rgb(30, 140, 80), text: WHITE }, bh * 0.45) {
                send = Some(ClientMsg::StartGame);
            }
        } else {
            text_l("Waiting for the host to start...", x + bw + g, by + bh * 0.5, (bh * 0.36).min(20.0 * k), th.text);
        }
        if button(&inp, Rect::new((w - 200.0 * k) / 2.0, by + bh + 12.0, 200.0 * k, bh), "Leave", true, &Btn { fill: rgb(60, 70, 84), text: WHITE }, bh * 0.42) {
            leave = true;
        }
        if let Some(msg) = send {
            self.audio.play(Sfx::Tap);
            net::send(&msg);
        }
        if leave {
            self.leave_match();
        }
    }

    fn waiting(&mut self, th: &Theme) {
        let (w, h) = (screen_width(), screen_height());
        let k = ui_k();
        let code = self.m.as_ref().map(|m| m.code.clone()).unwrap_or_default();
        text_c("Room code", w / 2.0, h * 0.2, 30.0 * k, th.dim);
        let bs = (h * 0.14).clamp(70.0, 130.0 * k);
        let total = bs * 4.0 + 14.0 * k * 3.0;
        for (i, ch) in code.chars().enumerate() {
            let r = Rect::new((w - total) / 2.0 + i as f32 * (bs + 14.0 * k), h * 0.28, bs, bs * 1.2);
            fill_round(r.x, r.y + 4.0, r.w, r.h, 14.0, Color::new(0.0, 0.0, 0.0, 0.4));
            fill_round(r.x, r.y, r.w, r.h, 14.0, rgb(250, 244, 226));
            text_c(&ch.to_string(), r.x + r.w / 2.0, r.y + r.h / 2.0, bs * 0.85, rgb(30, 40, 60));
        }
        let dots = ".".repeat(1 + (self.time * 2.0) as usize % 3);
        text_c(&format!("Waiting for an opponent{dots}"), w / 2.0, h * 0.28 + bs * 1.2 + 50.0 * k, 28.0 * k, th.text);
        text_c("Your game is listed under Join a Room.", w / 2.0, h * 0.28 + bs * 1.2 + 86.0 * k, 21.0 * k, th.dim);
        if button(&self.inp, Rect::new(w / 2.0 - 100.0 * k, h * 0.78, 200.0 * k, 56.0 * k), "Cancel", true, &Btn { fill: rgb(60, 70, 84), text: WHITE }, 24.0 * k) {
            self.leave_match();
        }
    }

    // ----------------------------------------------------------- placement

    /// Spend the points budget on a fleet.
    fn builder(&mut self, th: &Theme) {
        let (w, h) = (screen_width(), screen_height());
        let k = ui_k();
        let inp = self.inp;
        let seed = (get_time() * 1e6) as u64;
        let mut leave = false;
        let mut tapped = false;
        let Some(m) = self.m.as_mut() else { return };
        let rules = m.rules;
        let spent: u16 = m.kinds.iter().map(|s| s.cost()).sum();
        let cells: usize = m.kinds.iter().map(|s| s.len() as usize).sum();
        draw_rectangle(0.0, 0.0, w, h, Color::new(0.0, 0.02, 0.06, 0.55));
        text_c("Build your fleet", w / 2.0, h * 0.065, 34.0 * k, th.text);
        let status = format!("Points {}/{}   ·   Ships {}/{}   ·   Squares {}/{}", spent, rules.budget, m.kinds.len(), MAX_SHIPS, cells, rules.cell_limit());
        text_c(&status, w / 2.0, h * 0.125, (18.0 * k).min(w * 0.034), rgb(255, 220, 130));
        let pw = (w * 0.96).min(780.0 * k);
        let x = (w - pw) / 2.0;
        let rh = (h * 0.64) / ShipKind::CATALOG.len() as f32 - 6.0;
        let style = Btn { fill: rgb(48, 74, 110), text: WHITE };
        for (i, kind) in ShipKind::CATALOG.iter().filter(|s| rules.allows(**s)).enumerate() {
            let y = h * 0.165 + i as f32 * (rh + 6.0);
            panel(x, y, pw, rh, 10.0);
            text_l(kind.name(), x + 12.0, y + rh * 0.34, (rh * 0.4).min(22.0 * k), WHITE);
            let note = if rules.specials { format!("{} pts · {}", kind.cost(), kind.weapon().name()) } else { format!("{} pts", kind.cost()) };
            text_l(&note, x + 12.0, y + rh * 0.75, (rh * 0.27).min(15.0 * k), th.dim);
            let ps = (rh * 0.34).min(pw * 0.032);
            pips(x + pw * 0.42, y + rh * 0.5 - ps * 0.5, kind.len(), ps, true);
            let count = m.kinds.iter().filter(|s| *s == kind).count();
            let bs = rh - 8.0;
            let minus = Rect::new(x + pw - bs * 3.0 - 12.0, y + 4.0, bs, bs);
            let plus = Rect::new(x + pw - bs - 6.0, y + 4.0, bs, bs);
            let mut bigger = m.kinds.clone();
            bigger.push(*kind);
            if button(&inp, minus, "-", count > 0, &style, bs * 0.7) {
                if let Some(at) = m.kinds.iter().rposition(|s| s == kind) {
                    m.kinds.remove(at);
                    tapped = true;
                }
            }
            text_c(&count.to_string(), (minus.x + minus.w + plus.x) / 2.0, y + rh * 0.5, rh * 0.5, WHITE);
            if button(&inp, plus, "+", rules.check_fleet(&bigger).is_ok(), &style, bs * 0.7) {
                m.kinds = bigger;
                m.kinds.sort_by_key(|s| std::cmp::Reverse(s.cost()));
                tapped = true;
            }
        }
        let bh = (h * 0.08).clamp(42.0, 60.0 * k);
        let by = h - bh - 12.0;
        let bw = (pw - 24.0) / 4.0;
        let at = |i: usize| Rect::new(x + i as f32 * (bw + 8.0), by, bw, bh);
        if button(&inp, at(0), "Leave", true, &Btn { fill: rgb(130, 60, 50), text: WHITE }, bh * 0.36) {
            leave = true;
        }
        if button(&inp, at(1), "Clear", !m.kinds.is_empty(), &style, bh * 0.36) {
            m.kinds.clear();
            tapped = true;
        }
        if button(&inp, at(2), "Random", true, &style, bh * 0.36) {
            m.kinds = Fleet::random_kinds(&mut Rng::new(seed), &rules);
            tapped = true;
        }
        if button(&inp, at(3), "Deploy", rules.check_fleet(&m.kinds).is_ok(), &Btn { fill: rgb(30, 140, 80), text: WHITE }, bh * 0.4) {
            m.placing = vec![None; m.kinds.len()];
            m.held = None;
            m.building = false;
            tapped = true;
        }
        if tapped {
            self.audio.play(Sfx::Tap);
        }
        if leave {
            self.leave_match();
        }
    }

    fn placement(&mut self, th: &Theme) {
        if self.m.as_ref().is_some_and(|m| m.building) {
            self.builder(th);
            return;
        }
        let (w, h) = (screen_width(), screen_height());
        let k = ui_k();
        let portrait = h > w * 1.05;
        let m = 14.0 * k;
        let top_h = 56.0 * k;
        let (br, tray) = if portrait {
            let s = (w - 2.0 * m).min((h - top_h) * 0.54 / 1.07);
            let br = BoardRect::new((w - s) / 2.0, top_h, s);
            let ty = top_h + s * 1.07 + m;
            (br, Rect::new(m, ty, w - 2.0 * m, h - ty - m))
        } else {
            let s = ((h - top_h - m) / 1.07).min(w * 0.56);
            let br = BoardRect::new(m, top_h, s);
            (br, Rect::new(m * 2.0 + s, top_h, w - s - 3.0 * m, h - top_h - m))
        };
        let cam0 = Cam::fit(View::Fleet, br.full(), w, h, portrait, 0.0, if self.console { 0.95 } else { 1.2 }, self.console).zoomed(if self.console { 1.1 } else { 1.0 }, Vec2::ZERO);
        self.camera_input(br.full(), &cam0.zoomed(self.zoom, self.pan));
        let cam = cam0.zoomed(self.zoom, self.pan).orbited(self.yaw, self.pitch_off);
        let console = self.console;
        let env = world3d::env(self.theme, th);
        let detail = self.detail;
        let grid = self.grid;
        let blocked = self.multi_touch;
        let ctrl = self.ctrl_rect;

        let inp = self.inp;
        let time = self.time as f32;
        let right_click = self.right_click.is_some();
        let seed = (get_time() * 1e6) as u64;
        let mut do_ready = false;
        let mut do_random = false;
        let mut do_leave = false;
        let mut do_rotate = right_click;
        let mut do_edit = false;
        let mut sfx = vec![];
        {
            let m_ = self.m.as_mut().unwrap();
            let locked = m_.ready_sent;
            let board = m_.rules.board;
            let count = m_.kinds.len();
            let cell_at = |p: Vec2| if blocked || ctrl.contains(p) { None } else { cam.cell_at(Side::Own, p) };

            // pointer interactions on the board
            if !locked {
                if inp.pressed {
                    if let Some(c) = cell_at(inp.pos) {
                        if m_.held.is_none() {
                            let hit = (0..count).find(|&i| m_.placing[i].map(|(o, or)| ship_cells(m_.kinds[i], o, or).contains(&c)).unwrap_or(false));
                            if let Some(i) = hit {
                                let (o, or) = m_.placing[i].unwrap();
                                m_.grab = match or {
                                    Orient::H => c.x - o.x,
                                    Orient::V => c.y - o.y,
                                };
                                m_.pickup = Some((i as u8, c, o, or));
                                m_.held = Some((i as u8, or));
                                m_.placing[i] = None;
                            }
                        }
                    }
                }
                if let Some((id, or)) = m_.held {
                    let i = id as usize;
                    let len = m_.kinds[i].len() as i8;
                    let hov = if inp.down || inp.released { cell_at(inp.pos) } else { None };
                    m_.ghost = hov.map(|c| ghost_origin(c, or, len, m_.grab, board));
                    if inp.released {
                        let mut placed = false;
                        // tap on a picked-up ship without dragging = rotate in place
                        if let Some((pid, pc, po, por)) = m_.pickup {
                            if pid == id && cell_at(inp.pos) == Some(pc) {
                                let flipped = por.flip();
                                let o2 = ghost_origin(pc, flipped, len, 0, board);
                                let (no, nor) = if can_place_at(&m_.kinds, &m_.placing, i, o2, flipped, board, m_.zone) { (o2, flipped) } else { (po, por) };
                                m_.placing[i] = Some((no, nor));
                                m_.last_orient = nor;
                                m_.held = None;
                                placed = true;
                            }
                        }
                        if !placed {
                            if let Some(o) = m_.ghost {
                                if can_place_at(&m_.kinds, &m_.placing, i, o, or, board, m_.zone) {
                                    m_.placing[i] = Some((o, or));
                                    m_.last_orient = or;
                                    m_.held = None;
                                    sfx.push(Sfx::Peg);
                                    placed = true;
                                }
                            }
                        }
                        if !placed {
                            if let Some((pid, _, po, por)) = m_.pickup {
                                if pid == id {
                                    m_.placing[i] = Some((po, por)); // snap back
                                    m_.held = None;
                                }
                            }
                        }
                        m_.pickup = None;
                    }
                }
            }

            // ---- the 3D scene (drawn before the 2D tray so the tray sits on top)
            {
                clear_background(if console { rgb(24, 18, 15) } else { env.horizon });
                set_camera(&cam.camera3d());
                let mut mb = Mb::new();
                if console {
                    if let Some(a) = self.assets.as_ref() {
                        let tel = console::Telemetry { gauges: [1.0, 1.0, 0.0, 0.0], fleet: m_.kinds.clone(), ..Default::default() };
                        console::draw_scene(&mut mb, &cam, a, time, None, None, &[], detail, grid, &tel);
                    }
                } else if let Some(a) = self.assets.as_ref() {
                    world3d::draw_environment(&mut mb, &a.shaders, &cam, &env, time, &[Side::Own], grid);
                    world3d::draw_board(&mut mb, &cam, Side::Own, &env);
                    console::sea_rails(&mut mb, a, cam.origin(Side::Own));
                }
                let fo = cam.frame(Side::Own);
                let o = fo.o;
                let lift = if console { 0.12 } else { world3d::TILE_Y };
                let fade = if locked { 0.85 } else { 1.0 };
                if let Some((zx, zy, zw, zh)) = m_.zone {
                    for y in zy..zy + zh {
                        for x in zx..zx + zw {
                            world3d::draw_tile(&mut mb, &fo, Coord::new(x, y), Color::new(0.2, 1.0, 0.45, 0.42), lift + 0.01);
                        }
                    }
                }
                for i in 0..count {
                    if let Some((org, or)) = m_.placing[i] {
                        mb.warp = Some(world3d::scaled(o));
                        world3d::draw_ship(&mut mb, o, org, m_.kinds[i], or, 0, false, time, i as f32 * 1.7, fade, console);
                        mb.warp = None;
                    }
                }
                if let (Some((id, or)), Some(g), true) = (m_.held, m_.ghost, inp.down) {
                    let ok = can_place_at(&m_.kinds, &m_.placing, id as usize, g, or, board, m_.zone);
                    let col = if ok { Color::new(0.3, 1.0, 0.5, 0.4) } else { Color::new(1.0, 0.3, 0.3, 0.45) };
                    let kind = m_.kinds[id as usize];
                    for c in ship_cells(kind, g, or) {
                        if c.on(board) {
                            world3d::draw_tile(&mut mb, &fo, c, col, lift);
                        }
                    }
                    mb.warp = Some(world3d::scaled(o));
                    world3d::draw_ship(&mut mb, o, g, kind, or, 0, false, time, id as f32, 0.7, console);
                    mb.warp = None;
                }
                mb.flush();
                if let Some(a) = self.assets.as_ref() {
                    mb.flush_glass(&a.shaders);
                }
                set_default_camera();
                if !console {
                    board_labels(&cam, Side::Own, th, "YOUR WATERS");
                }
                text_c("Deploy your fleet", br.x + br.size / 2.0, top_h * 0.5, 28.0 * k, th.text);
            }

            // tray: one card per ship, wrapping into columns for big fleets
            let g = 6.0 * k;
            let cols = if portrait { 4 } else if count > 6 { 2 } else { 1 };
            let rows = count.div_ceil(cols).max(1);
            let list_h = tray.h * if portrait { 0.62 } else { 0.56 };
            let cw = (tray.w - g * (cols as f32 - 1.0)) / cols as f32;
            let ch = ((list_h - g * (rows as f32 - 1.0)) / rows as f32).min(62.0 * k);
            for i in 0..count {
                let r = Rect::new(tray.x + (i % cols) as f32 * (cw + g), tray.y + (i / cols) as f32 * (ch + g), cw, ch);
                let placed = m_.placing[i].is_some();
                let held = m_.held.map(|(id, _)| id as usize == i).unwrap_or(false);
                fill_round(r.x, r.y, r.w, r.h, 8.0, if placed { Color::new(0.1, 0.35, 0.2, 0.85) } else { Color::new(0.04, 0.08, 0.14, 0.82) });
                if held {
                    draw_rectangle_lines(r.x, r.y, r.w, r.h, 3.0, th.accent);
                }
                let kind = m_.kinds[i];
                let mut size = (r.h * 0.42).min(24.0 * k);
                let wide = measure(kind.name(), size).width;
                if wide > r.w * 0.9 {
                    size *= r.w * 0.9 / wide;
                }
                text_c(kind.name(), r.x + r.w / 2.0, r.y + r.h * 0.33, size, WHITE);
                let ps = (r.h * 0.2).min(r.w / 9.0);
                pips(r.x + r.w / 2.0 - kind.len() as f32 * (ps + 2.0) * 0.5, r.y + r.h * 0.65, kind.len(), ps, placed);
                if !locked && inp.tapped_in(r) && m_.held.is_none() {
                    let or = m_.placing[i].map(|p| p.1).unwrap_or(m_.last_orient);
                    m_.placing[i] = None;
                    m_.held = Some((i as u8, or));
                    m_.grab = 0;
                    sfx.push(Sfx::Tap);
                }
            }

            // buttons, two to a row
            let editable = m_.rules.budget > 0;
            let by = tray.y + list_h + g * 2.0;
            let lines = if editable { 3.0 } else { 2.0 };
            let bh = ((tray.y + tray.h - by - g * (lines - 1.0)) / lines).min(62.0 * k);
            let bw = (tray.w - g) / 2.0;
            let at = |c: usize, r: usize| Rect::new(tray.x + c as f32 * (bw + g), by + r as f32 * (bh + g), bw, bh);
            let all = m_.placing.iter().all(|p| p.is_some());
            let neutral = Btn { fill: rgb(48, 74, 110), text: WHITE };
            let text = (bh * 0.38).min(bw * 0.17);
            if button(&inp, at(0, 0), "Rotate", !locked && m_.held.is_some(), &neutral, text) {
                do_rotate = true;
            }
            if button(&inp, at(1, 0), "Randomize", !locked, &neutral, text) {
                do_random = true;
            }
            if button(&inp, at(0, 1), "Leave", true, &Btn { fill: rgb(130, 60, 50), text: WHITE }, text) {
                do_leave = true;
            }
            if button(&inp, at(1, 1), if locked { "Waiting..." } else { "READY!" }, !locked && all, &Btn { fill: rgb(30, 140, 80), text: WHITE }, text) {
                do_ready = true;
            }
            if editable && button(&inp, Rect::new(tray.x, by + 2.0 * (bh + g), tray.w, bh), "Edit fleet", !locked, &neutral, text) {
                do_edit = true;
            }
            if locked {
                let msg = if m_.opp_ready {
                    "Starting...".to_string()
                } else if m_.arena() {
                    format!("Waiting for the others ({}/{} deployed)...", m_.roster.iter().filter(|e| e.ready).count(), m_.roster.len())
                } else {
                    "Waiting for your opponent to deploy...".to_string()
                };
                text_c(&msg, br.x + br.size / 2.0, br.y + br.size * 0.5, 24.0 * k, Color::new(1.0, 1.0, 1.0, 0.95));
            }
            if do_rotate && !locked {
                if let Some((id, or)) = m_.held {
                    m_.held = Some((id, or.flip()));
                }
            }
            if do_random {
                let mut rng = Rng::new(seed);
                let f = match m_.zone {
                    Some(zone) => Fleet::scatter_in(&mut rng, &m_.kinds, board, zone, &std::collections::HashSet::new()).unwrap_or_default(),
                    None => Fleet::scatter(&mut rng, &m_.kinds, board),
                };
                for (i, s) in f.ships.iter().enumerate() {
                    m_.placing[i] = Some((s.origin, s.orient));
                }
                m_.held = None;
                m_.pickup = None;
                sfx.push(Sfx::Tap);
            }
            if do_edit {
                m_.building = true;
                m_.held = None;
                m_.pickup = None;
            }
            if do_ready {
                let ships: Vec<Placement> = (0..count)
                    .map(|i| {
                        let (o, or) = m_.placing[i].unwrap();
                        Placement { id: i as u8, kind: m_.kinds[i], origin: o, orient: or }
                    })
                    .collect();
                m_.ready_sent = true;
                net::send(&ClientMsg::PlaceFleet { ships });
                sfx.push(Sfx::Ready);
            }
        }
        for s in sfx {
            self.audio.play(s);
        }
        {
            let bs = (46.0 * k).min(br.size * 0.1);
            self.view_controls(br.x + br.size, br.y + br.size * 1.07 - bs - 4.0, bs);
        }
        if do_leave {
            self.pause = 2;
        }
    }

    // -------------------------------------------------------------- battle

    fn battle(&mut self, th: &Theme) {
        let (w, h) = (screen_width(), screen_height());
        let lay0 = self.layout();
        let area = Rect::new(0.0, lay0.top_h, w, lay0.hud.y - lay0.top_h);
        if !self.settings_open {
            self.camera_input(area, &lay0.cam);
        }
        let lay = self.layout();
        let srv_now = self.srv_now();
        self.draw_battle(&lay, th);
        let real = self.inp;
        if self.settings_open {
            self.inp = Input::default();
        }
        self.battle_ui(&lay, th, srv_now);
        if !self.settings_open {
            self.summary(&lay, th);
            let bs = (lay.top_h * 0.8).max(34.0);
            self.view_controls(w - 8.0, lay.top_h + 8.0, bs);
        }
        self.inp = real;
        if self.settings_open {
            draw_rectangle(0.0, 0.0, w, h, Color::new(0.0, 0.0, 0.0, 0.62));
            let k = ui_k();
            let two = w > h;
            let pw = if two { (w * 0.95).min(1040.0 * k) } else { (w * 0.92).min(620.0 * k) };
            let row_h = ((h * 0.6) / if two { 5.8 } else { 10.4 }).clamp(34.0, 76.0 * k);
            let x = (w - pw) / 2.0;
            text_c("Settings", w / 2.0, h * 0.08, 36.0 * k, th.text);
            let _ = self.settings_rows(th, x, h * 0.14, pw, row_h);
            let bh = (h * 0.075).clamp(44.0, 62.0 * k);
            if button(&self.inp, Rect::new((w - pw * 0.5) / 2.0, h - bh - 16.0 * k, pw * 0.5, bh), "Close", true, &Btn { fill: rgb(48, 74, 110), text: WHITE }, bh * 0.42) {
                self.settings_open = false;
            }
        }
    }

    /// The after-action report: shown once the wrecks have settled, and dismissible.
    fn summary(&mut self, lay: &Layout, th: &Theme) {
        let (inp, now) = (self.inp, self.time);
        let (w, k) = (screen_width(), ui_k());
        let Some(m) = self.m.as_mut() else { return };
        if !matches!(m.phase, Phase::Over { .. }) {
            return;
        }
        let Some(t0) = m.over_at else { return };
        if now - t0 < 4.0 {
            return;
        }
        let navy = Btn { fill: rgb(48, 74, 110), text: WHITE };
        if m.summary_hidden {
            let r = Rect::new(w * 0.5 - 90.0 * k, lay.top_h + 8.0, 180.0 * k, 40.0 * k);
            if button(&inp, r, "Battle report", true, &navy, r.h * 0.45) {
                m.summary_hidden = false;
            }
            return;
        }
        let tally = |shots: &[bool]| {
            let hits = shots.iter().filter(|h| **h).count();
            let (mut best, mut run) = (0, 0);
            for h in shots {
                run = if *h { run + 1 } else { 0 };
                best = best.max(run);
            }
            let rate = if shots.is_empty() { 0.0 } else { hits as f32 / shots.len() as f32 };
            (shots.len(), hits, rate, best)
        };
        let you = tally(&m.your_shots);
        let them = tally(&m.their_shots);
        let lost = m.fleet.iter().filter(|v| v.is_sunk()).count();
        let secs = (t0 - m.battle_began).max(0.0) as u32;
        let rank = match you.2 {
            r if r >= 0.5 => "Gunnery rating: ADMIRAL",
            r if r >= 0.35 => "Gunnery rating: CAPTAIN",
            r if r >= 0.22 => "Gunnery rating: LIEUTENANT",
            _ => "Gunnery rating: CADET",
        };
        let area_h = lay.hud.y - lay.top_h;
        let ph = (area_h * 0.86).min(470.0 * k);
        let pw = (w * 0.92).min(560.0 * k);
        let (x, y) = ((w - pw) / 2.0, lay.top_h + (area_h - ph) / 2.0);
        fill_round(x - 3.0, y - 3.0, pw + 6.0, ph + 6.0, 18.0, rgb(190, 152, 76));
        fill_round(x, y, pw, ph, 16.0, Color::new(0.03, 0.06, 0.12, 0.95));
        let line = ph / 11.6;
        let big = (line * 0.8).min(34.0 * k);
        let small = (line * 0.5).min(21.0 * k);
        let won = m.won.unwrap_or(false);
        text_c(if won { "VICTORY REPORT" } else { "DEFEAT REPORT" }, x + pw / 2.0, y + line * 0.8, big, if won { rgb(120, 255, 160) } else { rgb(255, 120, 108) });
        text_c(&format!("Battle time {}:{:02}", secs / 60, secs % 60), x + pw / 2.0, y + line * 1.65, small, th.dim);
        let cols = [x + pw * 0.07, x + pw * 0.62, x + pw * 0.84];
        text_c("YOU", cols[1], y + line * 2.55, small, rgb(255, 214, 120));
        text_c("ENEMY", cols[2], y + line * 2.55, small, rgb(255, 214, 120));
        let rows = [
            ("Squares fired on", you.0.to_string(), them.0.to_string()),
            ("Hits", you.1.to_string(), them.1.to_string()),
            ("Misses", (you.0 - you.1).to_string(), (them.0 - them.1).to_string()),
            ("Accuracy", format!("{:.0}%", you.2 * 100.0), format!("{:.0}%", them.2 * 100.0)),
            ("Longest hit streak", you.3.to_string(), them.3.to_string()),
            ("Ships sunk", m.enemy_sunk.len().to_string(), lost.to_string()),
        ];
        for (i, (label, a, b)) in rows.iter().enumerate() {
            let ry = y + line * (3.45 + i as f32 * 0.88);
            if i % 2 == 0 {
                draw_rectangle(x + pw * 0.035, ry - line * 0.42, pw * 0.93, line * 0.86, Color::new(1.0, 1.0, 1.0, 0.05));
            }
            text_l(label, cols[0], ry, small, WHITE);
            text_c(a, cols[1], ry, small, WHITE);
            text_c(b, cols[2], ry, small, WHITE);
        }
        // accuracy bar
        let by = y + line * 8.75;
        draw_rectangle(cols[0], by, pw * 0.86, line * 0.22, Color::new(1.0, 1.0, 1.0, 0.12));
        draw_rectangle(cols[0], by, pw * 0.86 * you.2 * ease(((now - t0) as f32 - 4.0) / 1.2), line * 0.22, rgb(90, 232, 128));
        text_c(rank, x + pw / 2.0, by + line * 0.72, small, rgb(255, 214, 120));
        let bh = (line * 1.1).min(52.0 * k);
        let by = y + ph - bh - line * 0.25;
        if button(&inp, Rect::new(x + pw * 0.06, by, pw * 0.42, bh), "View board", true, &navy, bh * 0.42) {
            m.summary_hidden = true;
        }
        if button(&inp, Rect::new(x + pw * 0.52, by, pw * 0.42, bh), "Back to Menu", true, &Btn { fill: rgb(200, 40, 34), text: WHITE }, bh * 0.42) {
            self.leave_match();
        }
    }

    fn draw_battle(&self, lay: &Layout, th: &Theme) {
        let Some(m) = self.m.as_ref() else { return };
        let t = self.time as f32;
        let now = self.time;
        let over = matches!(m.phase, Phase::Over { .. });
        let cam = &lay.cam;
        let e = world3d::env(self.theme, th);
        let console = self.console;
        let fr_own = cam.frame(Side::Own);
        let fr_en = cam.frame(Side::Enemy);
        let lift = if console { 0.12 } else { world3d::TILE_Y };

        let lit = (m.reticle.map(|c| c.y as usize), m.reticle.map(|c| c.x as usize));
        clear_background(if console { rgb(24, 18, 15) } else { e.horizon });
        set_camera(&cam.camera3d());
        let mut mb = Mb::new();
        if console {
            if let Some(a) = self.assets.as_ref() {
                let mut sunk = vec![0.0f32; m.enemy_kinds.len()];
                if m.arena() {
                    sunk = m.foes_sunk();
                } else {
                    for s in &m.enemy_sunk {
                        if let Some(f) = sunk.get_mut(s.id as usize) {
                            *f = 1.0;
                        }
                    }
                }
                console::draw_scene(&mut mb, cam, a, t, lit.0, lit.1, &sunk, self.detail, self.grid, &self.telemetry());
            }
        } else if let Some(a) = self.assets.as_ref() {
            world3d::draw_environment(&mut mb, &a.shaders, cam, &e, t, &[Side::Own, Side::Enemy], self.grid);
            for side in [Side::Own, Side::Enemy] {
                world3d::draw_board(&mut mb, cam, side, &e);
                console::sea_rails(&mut mb, a, cam.origin(side));
            }
        }

        // tinted tiles: selected ship + aim footprint
        if let Some(v) = m.sel.and_then(|i| m.fleet.get(i as usize)) {
            if !v.is_sunk() && !over {
                let pulse = 0.3 + 0.12 * (t * 4.0).sin();
                for c in v.cells() {
                    world3d::draw_tile(&mut mb, &fr_own, c, Color::new(1.0, 0.85, 0.2, pulse), lift);
                }
            }
        }
        let reticle_weapon = m.sel.and_then(|i| m.fleet.get(i as usize)).map_or(Weapon::Single, |v| armed(&m.rules, v));
        let board = m.rules.board;
        // sonar: the swept area flashes, contacts glow and then fade as the ships may have moved
        if let Some((contacts, centre, radius, born)) = &m.sonar {
            let age = (now - born) as f32;
            if age < 12.0 {
                let fade = (1.0 - (age - 8.0) / 4.0).clamp(0.0, 1.0);
                for dy in -radius..=*radius {
                    for dx in -radius..=*radius {
                        let c = centre.offset(dx, dy);
                        if !c.on(board) {
                            continue;
                        }
                        let found = contacts.contains(&c);
                        let pulse = 0.5 + 0.5 * (t * 5.0).sin();
                        let col = if found { Color::new(0.4, 1.0, 0.5, (0.45 + 0.35 * pulse) * fade) } else { Color::new(0.3, 0.9, 1.0, 0.16 * fade) };
                        world3d::draw_tile(&mut mb, &fr_en, c, col, lift + 0.01);
                    }
                }
            }
        }
        if let Some((centre, radius, born)) = m.swept {
            let age = (now - born) as f32;
            if age < 3.0 {
                for dy in -radius..=radius {
                    for dx in -radius..=radius {
                        let c = centre.offset(dx, dy);
                        if c.on(board) {
                            world3d::draw_tile(&mut mb, &fr_own, c, Color::new(1.0, 0.8, 0.2, 0.35 * (1.0 - age / 3.0)), lift);
                        }
                    }
                }
            }
        }
        // on the shared sea your own and your teammates' ships sit under the aim, so mark them
        if m.arena() && !over {
            for v in m.fleet.iter().filter(|v| !v.is_sunk()) {
                for c in v.cells() {
                    world3d::draw_tile(&mut mb, &fr_en, c, Color::new(0.35, 0.65, 1.0, 0.32), lift);
                }
            }
            for a in m.allies.iter().filter(|a| (a.damage.count_ones() as u8) < a.ship.kind.len()) {
                for c in a.ship.cells() {
                    world3d::draw_tile(&mut mb, &fr_en, c, Color::new(0.4, 1.0, 0.5, 0.26), lift);
                }
            }
        }
        if !over {
            if let Some(rc) = m.reticle {
                let r = m.rules.ping_radius();
                let area: Vec<(i8, i8)> = if m.ping_armed { (-r..=r).flat_map(|y| (-r..=r).map(move |x| (x, y))).collect() } else { weapon_cells(reticle_weapon).to_vec() };
                for (dx, dy) in area {
                    let c = rc.offset(dx, dy);
                    if c.on(board) {
                        let a = if (dx, dy) == (0, 0) { 0.5 } else { 0.3 };
                        let col = if m.ping_armed { Color::new(0.2, 0.9, 1.0, a) } else { Color::new(1.0, 0.25, 0.2, a) };
                        world3d::draw_tile(&mut mb, &fr_en, c, col, lift);
                    }
                }
            }
        }

        // your ships: guns train on whatever they were last ordered to fire on, and wrecks settle
        let sinking = |enemy: bool, id: u8| m.sunk_at.get(&(enemy, id)).map_or(1.0, |t0| ((now - t0) as f32 - 0.7) / SINK_TIME).clamp(0.0, 1.0);
        for v in &m.fleet {
            let vertical = v.orient == Orient::V;
            let up = if console { Vec3::ZERO } else { world3d::ride(cam.origin(Side::Own), v.origin, v.kind.len(), vertical, t, cam.target) };
            let order = m.gun_orders.get(&v.id).filter(|_| !v.is_sunk()).and_then(|&(c, t0)| {
                let age = (now - t0) as f32;
                (age < 3.6).then(|| world3d::Gun {
                    target: cam.cell_center(Side::Enemy, c),
                    swing: ease(age / (GUN_TRAIN * 0.9)) * (1.0 - ease((age - 2.6) / 1.0)),
                    recoil: if age >= GUN_TRAIN { (-(age - GUN_TRAIN) * 3.2).exp() } else { 0.0 },
                    flash: if (GUN_TRAIN..GUN_TRAIN + 0.22).contains(&age) { 1.0 - (age - GUN_TRAIN) / 0.22 } else { 0.0 },
                })
            });
            world3d::set_gun(order);
            if v.is_sunk() {
                let corner = fr_own.o + up + vec3(v.origin.x as f32, 0.0, v.origin.y as f32);
                // the open sea already draws a wreck low in the water, so raise it back and let it go down
                let p = sinking(false, v.id);
                let raise = if console { 0.0 } else { 0.4 * (1.0 - ease(p)) };
                let drop = if console { 0.42 } else { 0.22 };
                mb.warp = Some(world3d::scaled(fr_own.o + up) * Mat4::from_translation(Vec3::Y * raise) * world3d::sink_warp(corner, v.kind.len(), vertical, p, drop, v.id as f32 * 3.0 + 1.0));
            } else {
                mb.warp = Some(world3d::scaled(fr_own.o + up));
            }
            world3d::draw_ship(&mut mb, fr_own.o + up, v.origin, v.kind, v.orient, v.damage, v.is_sunk(), t, v.id as f32 * 1.7, 1.0, console);
            mb.warp = None;
            world3d::set_gun(None);
            if let Some(t0) = m.sunk_at.get(&(false, v.id)) {
                let at: Vec<Vec3> = v.cells().iter().map(|c| cam.cell_center(Side::Own, *c)).collect();
                world3d::draw_sinking(&mut mb, cam, &at, fr_own.n, (now - t0) as f32 - 0.4);
            }
        }
        // the enemy: wrecks as you sink them, and the survivors once the battle is decided
        let mut shown: Vec<(ShipReveal, bool, f32)> = m.enemy_sunk.iter().map(|s| (*s, true, 1.0)).collect();
        if let Some(t0) = m.over_at {
            for s in &m.enemy_reveal {
                if !m.enemy_sunk.iter().any(|x| x.id == s.id) {
                    let risen = ease(((now - t0) as f32 - 0.8 - s.id as f32 * 0.35) / 1.1);
                    if risen > 0.0 {
                        shown.push((*s, false, risen));
                    }
                }
            }
        }
        for (s, wreck, risen) in &shown {
            let vertical = s.orient == Orient::V;
            let p = if *wreck { sinking(true, s.id) } else { 0.0 };
            let seed = s.id as f32 * 3.0 + 2.0;
            let corner = vec3(s.origin.x as f32, 0.0, s.origin.y as f32);
            if console {
                // laid onto the upright board: its water plane becomes the face of the lid
                let face = Mat4::from_cols(fr_en.u.extend(0.0), (fr_en.n * 0.8 * world3d::square()).extend(0.0), fr_en.v.extend(0.0), (fr_en.o + fr_en.n * 0.05).extend(1.0));
                let sunk_in = Mat4::from_translation(Vec3::Y * (-(1.0 - risen) * 1.1));
                let heel = if *wreck { world3d::sink_warp(corner, s.kind.len(), vertical, p, 0.3, seed) } else { Mat4::IDENTITY };
                mb.warp = Some(face * sunk_in * heel);
                world3d::draw_ship(&mut mb, Vec3::ZERO, s.origin, s.kind, s.orient, if *wreck { 0xFF } else { 0 }, *wreck, t, s.id as f32 * 1.7, 1.0, true);
            } else {
                let up = world3d::ride(cam.origin(Side::Enemy), s.origin, s.kind.len(), vertical, t, cam.target) - Vec3::Y * ((1.0 - risen) * 1.2);
                let fit = world3d::scaled(fr_en.o + up);
                if *wreck {
                    let raise = Mat4::from_translation(Vec3::Y * (0.4 * (1.0 - ease(p))));
                    mb.warp = Some(fit * raise * world3d::sink_warp(fr_en.o + up + corner, s.kind.len(), vertical, p, 0.22, seed));
                } else {
                    mb.warp = Some(fit);
                }
                world3d::draw_ship(&mut mb, fr_en.o + up, s.origin, s.kind, s.orient, if *wreck { 0xFF } else { 0 }, *wreck, t, s.id as f32 * 1.7, 1.0, false);
            }
            mb.warp = None;
            if let Some(t0) = m.sunk_at.get(&(true, s.id)) {
                let at: Vec<Vec3> = s.cells().iter().map(|c| cam.cell_center(Side::Enemy, *c)).collect();
                world3d::draw_sinking(&mut mb, cam, &at, fr_en.n, (now - t0) as f32 - 0.4);
            }
        }
        // pegs stand out of the board along its normal
        for (marks, side) in [(&m.own_marks, Side::Own), (&m.enemy_marks, Side::Enemy)] {
            let n = cam.frame(side).n;
            for (c, mk) in marks.iter() {
                let at = cam.cell_center(side, *c);
                mb.warp = Some(world3d::scaled(at));
                world3d::draw_peg(&mut mb, at, n.normalize(), mk.hit, (now - mk.born) as f32);
                mb.warp = None;
            }
        }
        // wounded ships burn: scorch and embers now, shaded flames once the solid scene is down
        let mut fires = Vec::new();
        for v in &m.fleet {
            for i in 0..v.kind.len() {
                if v.damage & (1 << i) != 0 {
                    let c = v.cells()[i as usize];
                    let dy = if v.is_sunk() { 0.1 } else { 0.4 };
                    let up = if console { Vec3::ZERO } else { world3d::ride(cam.origin(Side::Own), v.origin, v.kind.len(), v.orient == Orient::V, t, cam.target) };
                    let pos = cam.cell_center(Side::Own, c) + vec3(0.0, dy, 0.0) + up;
                    let seed = c.x as f32 * 3.1 + c.y as f32 * 1.3;
                    world3d::draw_burn(&mut mb, cam, pos, t, seed);
                    fires.push(fx::Fire { pos, seed, size: world3d::square() * if v.is_sunk() { 1.18 } else { 1.45 } });
                }
            }
        }
        if !console {
            for s in &m.enemy_sunk {
                for c in s.cells() {
                    let pos = cam.cell_center(Side::Enemy, c) + vec3(0.0, 0.06, 0.0);
                    let seed = c.x as f32 * 3.1 + c.y as f32 * 1.3;
                    world3d::draw_burn(&mut mb, cam, pos, t, seed);
                    fires.push(fx::Fire { pos, seed, size: 0.72 * world3d::square() });
                }
            }
        }
        // reticle, queued targets and bombs last (translucent bits)
        if !over {
            if let Some(rc) = m.reticle {
                world3d::draw_reticle(&mut mb, &fr_en, rc, t, lift);
            }
            for (_, qc) in &m.queue {
                world3d::draw_queue_pad(&mut mb, &fr_en, *qc, t, lift);
            }
        }
        for p in &m.projs {
            if let Some((pos, dir, u)) = Self::bomb_state(p, &m.fleet, cam, now) {
                if !console {
                    let ground = vec3(pos.x, 0.1, pos.z);
                    let alt = (pos.y / 8.0).clamp(0.0, 1.0);
                    world3d::draw_ground_shadow(&mut mb, ground, 0.32 - alt * 0.15, 0.4 * (1.0 - alt * 0.5));
                }
                if self.realistic {
                    world3d::draw_missile(&mut mb, pos, dir, 1.55, t);
                    let past: Vec<Vec3> = (0..10).map(|k| Self::bomb_at(p, &m.fleet, cam, (u - k as f32 * 0.016).max(0.0)) - dir.normalize_or_zero() * 0.68).collect();
                    world3d::draw_missile_glow(&mut mb, cam, pos, dir, &past, t);
                } else {
                    for k in 1..9 {
                        let uu = (u - k as f32 * 0.018).max(0.0);
                        let tp = Self::bomb_at(p, &m.fleet, cam, uu);
                        let a = (1.0 - k as f32 / 9.0) * 0.55;
                        let col = if k < 3 { Color::new(1.0, 0.7, 0.2, a) } else { Color::new(0.75, 0.75, 0.78, a) };
                        mb.blob(tp, 0.055 + k as f32 * 0.01, col);
                    }
                    world3d::draw_bomb(&mut mb, pos, dir, 0.8, t);
                }
            }
        }
        if self.realistic {
            self.fx3.draw(&mut mb, cam);
        }
        mb.flush();
        if let Some(a) = self.assets.as_ref() {
            mb.flush_glass(&a.shaders);
            let (right, up) = cam.axes();
            a.shaders.fires(&fires, right, up, t);
            if self.realistic {
                a.shaders.blasts(&self.fx3.blasts, right, up, t);
            }
        }
        set_default_camera();

        if console {
            table::vignette(screen_width(), screen_height());
            // the target readout on the red display (the rest of the labelling is printed on the panels)
            let st = console::strip();
            let dp = cam.project(vec3(st.disp.x, console::STRIP_Y + 0.12, st.disp.y));
            let cp = cam.cell_px(vec3(st.disp.x, console::STRIP_Y, st.disp.y));
            let read = match m.reticle {
                Some(c) => format!("{}{}", (b'A' + c.y as u8) as char, c.x + 1),
                None => "--".to_string(),
            };
            text_c(&read, dp.x, dp.y - cp * 0.15, (cp * 1.0).clamp(14.0, 44.0), rgb(255, 214, 90));
            let step = if self.strip_letter { "LETTER?" } else { "NUMBER?" };
            text_c(step, dp.x, dp.y + cp * 0.7, (cp * 0.34).clamp(8.0, 18.0), rgb(255, 150, 120));
        }

        // queue numbers
        for (n, (_, qc)) in m.queue.iter().enumerate() {
            let wp = cam.cell_center(Side::Enemy, *qc) + fr_en.n * 0.5;
            let p = cam.project(wp);
            let sz = (cam.cell_px(wp) * 0.7).clamp(14.0, 34.0);
            text_c(&(n + 1).to_string(), p.x, p.y, sz, rgb(140, 220, 255));
        }

        // board labels (open-sea style only; the console has them printed on the boards)
        if !console {
            for (side, title) in [(Side::Own, "YOUR FLEET"), (Side::Enemy, "ENEMY WATERS")] {
                let o = cam.origin(side);
                let cpx = cam.cell_px(vec3(o.x + 5.0, 0.0, o.y + 5.0));
                let ls = (cpx * 0.42).clamp(10.0, 26.0);
                for i in 0..10 {
                    let letter = (b'A' + i as u8) as char;
                    let p = cam.project(vec3(o.x + i as f32 + 0.5, 0.1, o.y - 0.75));
                    text_c(&letter.to_string(), p.x, p.y, ls, th.text);
                    let p = cam.project(vec3(o.x - 0.8, 0.1, o.y + i as f32 + 0.5));
                    text_c(&(i + 1).to_string(), p.x, p.y, ls, th.text);
                }
                let tp = cam.project(vec3(o.x + 5.0, 0.2, o.y - 1.7));
                let tc = if side == Side::Enemy { rgb(255, 170, 150) } else { th.text };
                text_c(title, tp.x, tp.y, (cpx * 0.6).clamp(13.0, 30.0), tc);
            }
        }
    }

    fn battle_ui(&mut self, lay: &Layout, th: &Theme, srv_now: u64) {
        let (w, h) = (screen_width(), screen_height());
        let k = ui_k();
        let inp = self.inp;
        let time = self.time;
        let mut sends: Vec<ClientMsg> = vec![];
        let mut sfx: Vec<Sfx> = vec![];
        let mut leave = false;
        let mut toggle_sound = false;
        let mut cycle_view = false;
        let mut open_settings = false;
        let mut open_menu = false;
        let mut toast_msg: Option<&'static str> = None;
        let (queue_on, direct, multi, ctrl) = (self.queueing, self.direct, self.multi_touch, self.ctrl_rect);
        let right_click = self.right_click;
        let console = self.console;
        let mut strip_letter = self.strip_letter;
        {
            let m = self.m.as_mut().unwrap();
            let rt = m.rules.realtime;
            let over = matches!(m.phase, Phase::Over { .. });
            let queue_on = queue_on && m.rules.queue;
            if over || !queue_on {
                m.queue.clear();
            }
            let spectating = m.arena() && !over && !m.fleet.is_empty() && m.fleet.iter().all(|v| v.is_sunk());

            // ---- top bar
            grad_v(0.0, 0.0, w, lay.top_h * 1.1, Color::new(0.0, 0.02, 0.06, 0.62), Color::new(0.0, 0.02, 0.06, 0.0));
            let mode_txt = format!("{} · {}", m.rules.mode.name(), m.code);
            let chip = (lay.top_h * 0.34).min(21.0 * k);
            let cw = measure(&mode_txt, chip).width + 24.0;
            panel(10.0, lay.top_h * 0.5 - chip * 0.95, cw, chip * 1.9, chip * 0.95);
            text_l(&mode_txt, 22.0, lay.top_h * 0.5, chip, th.dim);
            let (status, scol) = if over {
                ("BATTLE OVER".to_string(), th.text)
            } else if rt {
                let start = m.fleet.iter().map(|v| v.fire_ready).min().unwrap_or(0);
                let _ = start;
                ("REAL-TIME · FIRE AT WILL".to_string(), rgb(255, 200, 80))
            } else if spectating {
                ("YOU'RE OUT - SPECTATING".to_string(), rgb(255, 200, 120))
            } else if m.arena() {
                let left = if m.deadline > srv_now { format!(" · {}s", (m.deadline - srv_now).div_ceil(1000)) } else { String::new() };
                match m.turn_who {
                    Some(t) if t == m.you => (format!("YOUR TURN{left}"), rgb(120, 255, 160)),
                    Some(t) => (format!("{}'S TURN{left}", m.name_of(t).to_uppercase()), rgb(255, 190, 130)),
                    None => ("GET READY".to_string(), th.text),
                }
            } else if m.my_turn {
                ("YOUR TURN".to_string(), rgb(120, 255, 160))
            } else {
                ("ENEMY'S TURN".to_string(), rgb(255, 150, 120))
            };
            // the status sits in a pill with a dot in its colour, so it reads at a glance without shouting
            let ssz = (lay.top_h * 0.4).min(24.0 * k);
            let sw = measure(&status, ssz).width + ssz * 2.6;
            let sx = (w - sw) / 2.0;
            panel(sx, lay.top_h * 0.5 - ssz * 1.0, sw, ssz * 2.0, ssz);
            draw_circle(sx + ssz * 0.95, lay.top_h * 0.5, ssz * 0.28, scol);
            text_l(&status, sx + ssz * 1.6, lay.top_h * 0.5, ssz, scol);
            let bsz = lay.top_h * 0.78;
            let r_menu = Rect::new(w - bsz - 8.0, (lay.top_h - bsz) / 2.0, bsz, bsz);
            let r_snd = Rect::new(r_menu.x - bsz - 8.0, r_menu.y, bsz, bsz);
            let r_view = Rect::new(r_snd.x - bsz - 8.0, r_menu.y, bsz, bsz);
            if icon_button(&inp, r_snd, Icon::Sound(self.audio.enabled), false) {
                toggle_sound = true;
            }
            if icon_button(&inp, r_view, Icon::View, false) {
                cycle_view = true;
            }
            if icon_button(&inp, r_menu, Icon::Menu, false) {
                open_menu = true;
            }
            let _ = (&mut leave, &mut open_settings);

            // ---- event note: a small quiet line tucked under the top bar, out of the way of the boards
            if let Some((txt, t0, col)) = &m.banner {
                let age = (time - t0) as f32;
                if age < 2.4 {
                    let a = (age / 0.3).min(1.0) * (1.0 - (age - 1.7) / 0.7).clamp(0.0, 1.0);
                    let size = (15.0 * k).clamp(13.0, 22.0);
                    let wide = measure(txt, size).width;
                    let mid = lay.top_h + size * 1.15;
                    fill_round(10.0, mid - size * 0.78, wide + 20.0, size * 1.56, size * 0.5, Color::new(0.0, 0.02, 0.06, 0.42 * a));
                    text_l(txt, 20.0, mid, size, alpha(mix_to_white(*col), 0.82 * a));
                }
            }

            // ---- arena scoreboard: who is still afloat, and whose go it is
            if m.arena() && !m.roster.is_empty() {
                let size = (13.0 * k).clamp(11.0, 17.0);
                let row = size * 1.55;
                let y0 = lay.top_h + size * 3.1;
                let teams = m.rules.teams > 0;
                let pw = size * 12.5;
                fill_round(8.0, y0 - size * 0.7, pw, row * m.roster.len() as f32 + size * 0.5, 8.0, Color::new(0.0, 0.02, 0.06, 0.4));
                for (i, e) in m.roster.iter().enumerate() {
                    let y = y0 + i as f32 * row;
                    let col = if teams { team_col(e.team) } else { slot_col(e.slot as usize) };
                    let fade = if e.alive { 1.0 } else { 0.4 };
                    if m.turn_who == Some(e.slot) && !over && e.alive {
                        draw_rectangle(10.0, y - row * 0.45, pw - 4.0, row * 0.9, Color::new(1.0, 1.0, 1.0, 0.13));
                    }
                    draw_circle(8.0 + size * 0.85, y, size * 0.34, alpha(col, fade));
                    let name = m.name_of(e.slot);
                    text_l(&name, 8.0 + size * 1.6, y, size, alpha(if e.slot == m.you { rgb(255, 230, 150) } else { WHITE }, fade));
                    if e.alive {
                        pips(8.0 + size * 8.2, y - size * 0.3, e.ships.min(6), size * 0.55, true);
                    } else {
                        text_l("out", 8.0 + size * 8.2, y, size * 0.9, alpha(th.dim, 0.8));
                    }
                }
            }

            // ---- pointer aiming
            let floating = if lay.hud.w > lay.hud.h * 6.0 && !over && (m.rules.moving || m.rules.pings > 0) { (lay.hud.h * 0.66).max(40.0) + 8.0 } else { 0.0 };
            let in_scene = |p: Vec2| p.y > lay.top_h && p.y < lay.hud.y - floating && !ctrl.contains(p);
            let aim_ok = !over && !multi && in_scene(inp.press_pos) && lay.cam.cell_at(Side::Enemy, inp.press_pos).is_some();
            // a left click (or tap) released on enemy water
            let mut tapped: Option<Coord> = None;
            if aim_ok && (inp.down || inp.pressed || inp.released) {
                if let Some(c) = lay.cam.cell_at(Side::Enemy, inp.pos) {
                    m.reticle = Some(c);
                    if inp.released {
                        tapped = Some(c);
                    }
                }
            }
            // a right click cancels: sonar first, then the queued shot under the pointer, else the latest
            if let Some(p) = right_click.filter(|p| !over && in_scene(*p)) {
                if m.ping_armed {
                    m.ping_armed = false;
                } else if let Some(at) = lay.cam.cell_at(Side::Enemy, p).and_then(|c| m.queue.iter().position(|q| q.1 == c)) {
                    m.queue.remove(at);
                } else if m.queue.pop().is_none() {
                    m.reticle = None;
                }
                sfx.push(Sfx::Tap);
            }
            // console strip: pick a letter, then a number, then FIRE/ENTER (like the real game)
            let mut strip_fire = false;
            if console && !over && !multi && inp.released && in_scene(inp.press_pos) {
                let st = console::strip();
                let hit_at = |p: Vec2| st.pick(&lay.cam, p);
                match (hit_at(inp.press_pos), hit_at(inp.pos)) {
                    (Some(console::StripHit::Button(a)), Some(console::StripHit::Button(b))) if a == b && (a as i8) < m.rules.board => {
                        let cur = m.reticle.unwrap_or(Coord::new(0, 0));
                        m.reticle = Some(if strip_letter { Coord::new(cur.x, a as i8) } else { Coord::new(a as i8, cur.y) });
                        strip_letter = !strip_letter;
                        sfx.push(Sfx::Tap);
                    }
                    (Some(console::StripHit::Fire), Some(console::StripHit::Fire)) => strip_fire = true,
                    (Some(console::StripHit::On), Some(console::StripHit::On)) => toggle_sound = true,
                    _ => {}
                }
            }
            // tap an own ship to select it
            if !over && !multi && inp.released && in_scene(inp.press_pos) {
                if let (Some(a), Some(b)) = (lay.cam.cell_at(Side::Own, inp.press_pos), lay.cam.cell_at(Side::Own, inp.pos)) {
                    if a == b {
                        if let Some(v) = m.fleet.iter().find(|v| !v.is_sunk() && v.cells().contains(&a)) {
                            m.sel = Some(v.id);
                            sfx.push(Sfx::Tap);
                        }
                    }
                }
            }

            // ---- HUD
            let hud = lay.hud;
            if console {
                fill_round(hud.x - 2.0, hud.y - 2.0, hud.w + 4.0, hud.h + 4.0, 18.0, rgb(52, 64, 98));
                fill_round(hud.x, hud.y, hud.w, hud.h, 16.0, rgb(16, 22, 42));
                for i in 0..8 {
                    draw_circle(hud.x + 10.0 + i as f32 * 9.0, hud.y + hud.h - 8.0, 2.0, rgb(8, 10, 18));
                }
            } else {
                panel(hud.x, hud.y, hud.w, hud.h, 16.0);
            }
            let g = hud.w * 0.008;
            let single = hud.w > hud.h * 6.0;
            let cards_w = if single { hud.w * 0.74 } else { hud.w };
            let slots = m.fleet.len().max(1);
            let cw = (cards_w - g * (slots as f32 + 1.0)) / slots as f32;
            let ch = if single { hud.h - g } else { hud.h * 0.57 };
            if !m.fleet.is_empty() && !(single && over) {
                for i in 0..slots {
                    let r = Rect::new(hud.x + g + i as f32 * (cw + g), hud.y + g, cw, ch - g);
                    if let Some(v) = m.fleet.get(i) {
                        draw_card(r, v, th, m.sel == Some(i as u8), srv_now, rt, time, k);
                        if !over && !v.is_sunk() && inp.tapped_in(r) {
                            m.sel = Some(i as u8);
                            sfx.push(Sfx::Tap);
                        }
                    }
                }
            }
            // on one row, the hint, move pad and end-of-game buttons float just above the bar
            let row_h = if single { (hud.h * 0.66).max(40.0) } else { hud.h - ch - g * 1.5 };
            let row_y = if single { hud.y - row_h - 6.0 } else { hud.y + ch + g * 0.5 };
            let (row_y, row_h) = if single && over { (hud.y + g, hud.h - g * 2.0) } else { (row_y, row_h) };

            if over {
                let won = m.won.unwrap_or(false);
                let (t, c) = if m.opp_left { ("Opponent left. You win!", rgb(120, 255, 160)) } else if won { ("VICTORY!", rgb(120, 255, 160)) } else { ("DEFEAT", rgb(255, 110, 100)) };
                text_c(t, hud.x + hud.w * 0.3, row_y + row_h * 0.5, (row_h * 0.55).min(46.0 * k), c);
                if button(&inp, Rect::new(hud.x + hud.w * 0.58, row_y, hud.w * 0.38, row_h), "Back to Menu", true, &Btn { fill: rgb(48, 74, 110), text: WHITE }, row_h * 0.4) {
                    leave = true;
                }
            } else {
                // fire
                let fw = if single { hud.w - cards_w - g } else { (hud.w * 0.3).min(300.0 * k) };
                let fire_full = Rect::new(hud.x + hud.w - fw - g, if single { hud.y + g } else { row_y }, fw, if single { hud.h - g * 2.0 } else { row_h });
                let sel_view = m.sel.and_then(|i| m.fleet.get(i as usize)).copied();
                let turn_view = m.fleet.iter().find(|v| !v.is_sunk()).copied();

                // ---- queued shots fire themselves as soon as their ship (or the turn) is ready
                if !m.queue.is_empty() {
                    if rt {
                        let alive: Vec<bool> = m.fleet.iter().map(|v| !v.is_sunk()).collect();
                        m.queue.retain(|(sid, _)| alive.get(*sid as usize).copied().unwrap_or(false));
                        let ready = m.queue.iter().position(|(sid, _)| m.fleet.get(*sid as usize).map(|v| srv_now >= v.fire_ready).unwrap_or(false));
                        if let Some(i) = ready {
                            let (sid, target) = m.queue.remove(i);
                            sends.push(ClientMsg::Fire { ship: sid, target });
                            if let Some(f) = m.fleet.get_mut(sid as usize) {
                                let wait = if m.rules.specials { f.kind.weapon() } else { Weapon::Single }.cooldown_ms();
                                f.fire_ready = srv_now + wait;
                            }
                            sfx.push(Sfx::Tap);
                        }
                    } else if m.my_turn && !m.busy {
                        while !m.queue.is_empty() {
                            let (sid, target) = m.queue.remove(0);
                            if m.enemy_marks.contains_key(&target) {
                                continue; // already shot there
                            }
                            let ship = m.fleet.get(sid as usize).filter(|v| !v.is_sunk()).map(|v| v.id).or_else(|| m.fleet.iter().find(|v| !v.is_sunk()).map(|v| v.id));
                            if let Some(ship) = ship {
                                sends.push(ClientMsg::Fire { ship, target });
                                m.busy = true;
                                sfx.push(Sfx::Tap);
                            }
                            break;
                        }
                    }
                }
                let qlen = m.queue.len();

                let shooter: Option<ShipView> = if rt { sel_view.filter(|v| !v.is_sunk()) } else { sel_view.filter(|v| !v.is_sunk()).or(turn_view) };
                let ready_now = match shooter {
                    Some(v) => {
                        if rt {
                            srv_now >= v.fire_ready
                        } else {
                            m.my_turn && !m.busy
                        }
                    }
                    None => false,
                };
                // while reloading or waiting your turn, a click simply places a queued shot
                let waiting = queue_on && !ready_now;
                let mut ping_at: Option<Coord> = None;
                let mut direct_target: Option<Coord> = None;
                if m.ping_armed {
                    ping_at = tapped;
                } else if let Some(c) = tapped {
                    if waiting {
                        if shooter.is_some() && !m.queue.iter().any(|q| q.1 == c) {
                            if m.queue.len() < 2 {
                                m.queue.push((shooter.map_or(0, |v| v.id), c));
                                sfx.push(Sfx::Tap);
                            } else {
                                toast_msg = Some("Queue is full - right click to cancel");
                            }
                        }
                    } else if direct {
                        direct_target = Some(c);
                    }
                }
                let qlen = m.queue.len();
                let have_target = m.reticle.is_some() && !m.ping_armed;
                let can_fire = ready_now && have_target;
                let can_queue = queue_on && !ready_now && shooter.is_some() && have_target && qlen < 2;
                let enabled = can_fire || can_queue;
                let (fire_r, clr_r) = if qlen > 0 {
                    (Rect::new(fire_full.x, fire_full.y, fire_full.w * 0.72, fire_full.h), Some(Rect::new(fire_full.x + fire_full.w * 0.75, fire_full.y, fire_full.w * 0.25, fire_full.h)))
                } else {
                    (fire_full, None)
                };
                let queue_mode = can_queue && !can_fire;
                let key_fire = is_key_pressed(KeyCode::Space);
                let plain_label = if queue_mode { "QUEUE" } else if console { "FIRE/ENTER" } else { "FIRE!" };
                let two_line = m.rules.specials && sel_view.is_some();
                let fire_label = if two_line { "" } else { plain_label };
                let fill = if queue_mode { rgb(40, 120, 170) } else { rgb(200, 40, 34) };
                let label_size = (fire_r.h * 0.42).min(fire_r.w * 0.17);
                let fire_clicked = button(&inp, fire_r, fire_label, enabled, &Btn { fill, text: WHITE }, label_size);
                if two_line {
                    if let Some(v) = sel_view {
                        let wp = armed(&m.rules, &v);
                        let tc = if enabled { WHITE } else { Color::new(0.8, 0.82, 0.85, 0.8) };
                        text_c(plain_label, fire_r.x + fire_r.w / 2.0, fire_r.y + fire_r.h * 0.36, (fire_r.h * 0.36).min(fire_r.w * 0.15), tc);
                        let sub = if queue_mode { format!("{}/2 queued", qlen) } else { format!("{} · {} cells", wp.name(), wp.offsets().len()) };
                        text_c(&sub, fire_r.x + fire_r.w / 2.0, fire_r.y + fire_r.h * 0.77, (fire_r.h * 0.2).clamp(11.0, 17.0 * k), alpha(tc, 0.9));
                    }
                }
                if let Some(cr) = clr_r {
                    if button(&inp, cr, "CLR", true, &Btn { fill: rgb(90, 96, 108), text: WHITE }, cr.h * 0.3) {
                        m.queue.clear();
                        sfx.push(Sfx::Tap);
                    }
                }
                if m.ping_armed && strip_fire {
                    ping_at = m.reticle;
                    strip_fire = false;
                }
                if let Some(target) = ping_at {
                    sends.push(ClientMsg::Ping { target });
                    m.ping_armed = false;
                }
                let want = fire_clicked || (key_fire && enabled) || direct_target.is_some() || strip_fire;
                if want {
                    let target = direct_target.or(m.reticle);
                    match (shooter, target) {
                        (Some(v), Some(target)) => {
                            if ready_now {
                                sends.push(ClientMsg::Fire { ship: v.id, target });
                                if rt {
                                    if let Some(f) = m.fleet.get_mut(v.id as usize) {
                                        f.fire_ready = srv_now + armed(&m.rules, &v).cooldown_ms();
                                    }
                                } else {
                                    m.busy = true;
                                }
                            } else if queue_on && qlen < 2 {
                                m.queue.push((v.id, target));
                                sfx.push(Sfx::Tap);
                            } else if direct_target.is_some() {
                                toast_msg = Some(if queue_on { "Queue is full (2 shots)" } else { "Not ready to fire yet" });
                            }
                        }
                        (None, _) if direct_target.is_some() => {
                            toast_msg = Some("Select a ship first");
                        }
                        _ => {}
                    }
                }
                // movement pad / hint
                // sonar sits at the end of the move pad, or at the left when ships can't move
                let allows = m.rules.moving;
                let mut hint_x = 0.0;
                if m.rules.pings > 0 {
                    let bs = row_h.min((fire_r.x - hud.x - g * 3.0) / 5.3);
                    let pr = if allows {
                        let bs = row_h.min((hud.w * 0.6) / 7.5);
                        Rect::new(hud.x + g + 4.0 * (bs + g * 0.5) + bs * 1.3 + g, row_y, bs * 1.9, row_h)
                    } else {
                        hint_x = bs * 2.0 + g;
                        Rect::new(hud.x, row_y, bs * 2.0, row_h)
                    };
                    let charged = if rt { srv_now >= m.ping_ready } else { m.my_turn && !m.busy && m.ping_ready == 0 };
                    let label = if m.pings_left >= UNLIMITED {
                        "PING".to_string()
                    } else if rt && !charged && m.pings_left > 0 {
                        format!("PING {:.0}s", (m.ping_ready - srv_now) as f32 / 1000.0)
                    } else {
                        format!("PING {}", m.pings_left)
                    };
                    let fill = if m.ping_armed { rgb(20, 170, 150) } else { rgb(30, 100, 130) };
                    let ok = m.pings_left > 0 && charged;
                    if (button(&inp, pr, &label, ok, &Btn { fill, text: WHITE }, (row_h * 0.4).min(pr.w * 0.2))) || (ok && is_key_pressed(KeyCode::P)) {
                        m.ping_armed = !m.ping_armed;
                        sfx.push(Sfx::Tap);
                    }
                }
                if allows {
                    let bs = row_h.min((hud.w * 0.6) / 7.5);
                    let can_move = match sel_view {
                        Some(v) if !v.is_sunk() => {
                            if rt { srv_now >= v.move_ready } else { m.my_turn && !m.busy }
                        }
                        _ => false,
                    };
                    let st = Btn { fill: if console { rgb(40, 52, 84) } else { rgb(40, 100, 150) }, text: WHITE };
                    let mut mv: Option<MoveAction> = None;
                    let keys = [
                        (Dir::Left, KeyCode::Left),
                        (Dir::Up, KeyCode::Up),
                        (Dir::Down, KeyCode::Down),
                        (Dir::Right, KeyCode::Right),
                    ];
                    for (i, (d, key)) in keys.iter().enumerate() {
                        let r = Rect::new(hud.x + g + i as f32 * (bs + g * 0.5), row_y, bs, row_h);
                        let clicked = button(&inp, r, "", can_move, &st, bs * 0.4);
                        draw_arrow(r, *d, if can_move { if console { rgb(255, 214, 70) } else { WHITE } } else { Color::new(1.0, 1.0, 1.0, 0.4) });
                        if (clicked || (is_key_pressed(*key) && can_move)) && can_move {
                            mv = Some(MoveAction::Shift(*d));
                        }
                    }
                    let rr = Rect::new(hud.x + g + 4.0 * (bs + g * 0.5), row_y, bs * 1.3, row_h);
                    if (button(&inp, rr, "Rotate", can_move, &st, (bs * 0.28).max(13.0)) || (is_key_pressed(KeyCode::R) && can_move)) && can_move {
                        mv = Some(MoveAction::Rotate);
                    }
                    if let (Some(a), Some(v)) = (mv, sel_view) {
                        sends.push(ClientMsg::Move { ship: v.id, action: a });
                        if rt {
                            if let Some(f) = m.fleet.get_mut(v.id as usize) {
                                f.move_ready = srv_now + m.rules.move_cooldown_ms;
                            }
                        } else {
                            m.busy = true;
                        }
                    }
                    if rt {
                        if let Some(v) = sel_view {
                            if srv_now < v.move_ready {
                                let s = (v.move_ready - srv_now) as f32 / 1000.0;
                                text_c(&format!("engines {s:.1}s"), hud.x + g + 2.6 * bs, row_y - 4.0, 16.0 * k, alpha(th.dim, 0.9));
                            }
                        }
                    }
                } else {
                    let hint = if m.ping_armed {
                        "Tap enemy waters to ping - right click cancels".to_string()
                    } else if m.busy {
                        "Bomb away...".to_string()
                    } else if m.my_turn {
                        if direct { "Tap enemy waters to fire!".to_string() } else { "Tap enemy waters to aim, then FIRE!".to_string() }
                    } else if queue_on {
                        format!("Click to queue shots, right click cancels ({}/2)", m.queue.len())
                    } else if spectating {
                        "You are out - enjoy the show".to_string()
                    } else if let (true, Some(t)) = (m.arena(), m.turn_who) {
                        format!("{} is aiming", m.name_of(t))
                    } else {
                        "Hold fire — enemy is aiming".to_string()
                    };
                    let size = (row_h * 0.42).clamp(13.0, 20.0 * k);
                    let mid = row_y + row_h * if single { 0.74 } else { 0.5 };
                    if single {
                        let wide = measure(&hint, size).width;
                        panel(hud.x + hint_x, mid - size * 0.75, wide + 22.0, size * 1.5, 8.0);
                    }
                    text_l(&hint, hud.x + hint_x + if single { 11.0 } else { g * 2.0 }, mid, size, th.text);
                }
            }
            // digits select ships
            for (i, key) in [KeyCode::Key1, KeyCode::Key2, KeyCode::Key3, KeyCode::Key4, KeyCode::Key5, KeyCode::Key6, KeyCode::Key7, KeyCode::Key8, KeyCode::Key9].iter().enumerate() {
                if is_key_pressed(*key) {
                    if m.fleet.get(i).map(|v| !v.is_sunk()).unwrap_or(false) {
                        m.sel = Some(i as u8);
                    }
                }
            }
        }
        for s in sends {
            net::send(&s);
        }
        for s in sfx {
            self.audio.play(s);
        }
        self.strip_letter = strip_letter;
        if open_settings {
            self.settings_open = true;
        }
        if open_menu {
            self.pause = 1;
            self.audio.play(Sfx::Tap);
        }
        if let Some(msg) = toast_msg {
            self.toast(msg);
        }
        if cycle_view {
            self.view_prev = self.view;
            self.view = self.view.next();
            self.view_t0 = self.time;
        }
        if toggle_sound {
            let on = !self.audio.enabled;
            self.audio.set_enabled(on);
            net::store_set(net::KEY_SOUND, on as i32);
        }
        if leave {
            self.leave_match();
        }
    }
}

/// Softens a message colour so event notes don't shout.
fn mix_to_white(c: Color) -> Color {
    world3d::mix(c, WHITE, 0.45)
}

fn ship_cells(kind: ShipKind, o: Coord, or: Orient) -> Vec<Coord> {
    battleship_core::Ship::new(kind, o, or).cells()
}

fn ghost_origin(c: Coord, or: Orient, len: i8, grab: i8, board: i8) -> Coord {
    match or {
        Orient::H => Coord::new((c.x - grab).clamp(0, board - len), c.y),
        Orient::V => Coord::new(c.x, (c.y - grab).clamp(0, board - len)),
    }
}

fn can_place_at(kinds: &[ShipKind], placing: &[Option<(Coord, Orient)>], id: usize, o: Coord, or: Orient, board: i8, zone: Option<(i8, i8, i8, i8)>) -> bool {
    let cells = ship_cells(kinds[id], o, or);
    if cells.iter().any(|c| !c.on(board)) {
        return false;
    }
    if let Some((zx, zy, zw, zh)) = zone {
        if cells.iter().any(|c| c.x < zx || c.x >= zx + zw || c.y < zy || c.y >= zy + zh) {
            return false;
        }
    }
    placing.iter().enumerate().all(|(j, p)| match p {
        Some((po, por)) if j != id => {
            let other = ship_cells(kinds[j], *po, *por);
            !cells.iter().any(|c| other.contains(c))
        }
        _ => true,
    })
}

/// The pattern a ship fires right now: its special if the match allows it and it is loaded.
fn armed(rules: &RuleSet, v: &ShipView) -> Weapon {
    if rules.specials && (rules.realtime || v.reload == 0) {
        v.kind.weapon()
    } else {
        Weapon::Single
    }
}

/// Column letters, row numbers and a title around a 3D board, drawn in 2D at projected positions.
fn board_labels(cam: &Cam, side: Side, th: &Theme, title: &str) {
    let o = cam.origin(side);
    let n = world3d::board();
    let k = world3d::square();
    let cpx = cam.cell_px(vec3(o.x + 5.0, 0.0, o.y + 5.0)) * k;
    let ls = (cpx * 0.42).clamp(9.0, 26.0);
    for i in 0..n {
        let letter = (b'A' + i as u8) as char;
        let along = (i as f32 + 0.5) * k;
        let p = cam.project(vec3(o.x + along, 0.1, o.y - 0.75));
        text_c(&letter.to_string(), p.x, p.y, ls, th.text);
        let p = cam.project(vec3(o.x - 0.8, 0.1, o.y + along));
        text_c(&(i + 1).to_string(), p.x, p.y, ls, th.text);
    }
    let tp = cam.project(vec3(o.x + 5.0, 0.2, o.y - 1.7));
    text_c(title, tp.x, tp.y, (cpx * 0.7).clamp(13.0, 30.0), th.text);
}

fn pips(x: f32, y: f32, n: u8, size: f32, filled: bool) {
    for i in 0..n {
        let c = if filled { rgb(90, 220, 140) } else { rgb(200, 210, 222) };
        draw_rectangle(x + i as f32 * (size + 2.0), y, size, size, c);
    }
}

fn draw_speaker(r: Rect, on: bool) {
    let c = vec2(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let u = r.w.min(r.h) * 0.14;
    draw_rectangle(c.x - u * 2.2, c.y - u * 0.9, u * 1.4, u * 1.8, WHITE);
    draw_triangle(c + vec2(-u * 0.8, -u * 0.9), c + vec2(-u * 0.8, u * 0.9), c + vec2(u * 0.9, 0.0) + vec2(0.0, 0.0), WHITE);
    draw_triangle(c + vec2(-u * 0.8, -u * 0.9), c + vec2(u * 0.9, -u * 2.0), c + vec2(u * 0.9, u * 2.0), WHITE);
    draw_triangle(c + vec2(-u * 0.8, -u * 0.9), c + vec2(u * 0.9, u * 2.0), c + vec2(-u * 0.8, u * 0.9), WHITE);
    if on {
        draw_circle_lines(c.x + u * 0.9, c.y, u * 1.5, 2.0, WHITE);
    } else {
        draw_line(c.x - u * 2.4, c.y + u * 2.2, c.x + u * 2.4, c.y - u * 2.2, 3.0, rgb(255, 90, 80));
    }
}

fn draw_arrow(r: Rect, d: Dir, col: Color) {
    let c = vec2(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let s = r.w.min(r.h) * 0.26;
    let (a, b, cc) = match d {
        Dir::Up => (c + vec2(0.0, -s), c + vec2(-s, s * 0.8), c + vec2(s, s * 0.8)),
        Dir::Down => (c + vec2(0.0, s), c + vec2(-s, -s * 0.8), c + vec2(s, -s * 0.8)),
        Dir::Left => (c + vec2(-s, 0.0), c + vec2(s * 0.8, -s), c + vec2(s * 0.8, s)),
        Dir::Right => (c + vec2(s, 0.0), c + vec2(-s * 0.8, -s), c + vec2(-s * 0.8, s)),
    };
    draw_triangle(a, b, cc, col);
}

#[allow(clippy::too_many_arguments)]
fn draw_card(r: Rect, v: &ShipView, th: &Theme, selected: bool, srv_now: u64, rt: bool, time: f64, k: f32) {
    let sunk = v.is_sunk();
    fill_round(r.x, r.y, r.w, r.h, 10.0, if sunk { Color::new(0.2, 0.04, 0.04, 0.85) } else { Color::new(0.03, 0.07, 0.13, 0.82) });
    if selected && !sunk {
        draw_rectangle_lines(r.x, r.y, r.w, r.h, 3.0, th.accent);
    }
    // the name leads: as large as the card allows
    let name = v.kind.name();
    let mut ns = (r.h * 0.42).min(28.0 * k).max(14.0);
    let wide = measure(name, ns).width;
    if wide > r.w * 0.93 {
        ns *= r.w * 0.93 / wide;
    }
    text_c(name, r.x + r.w / 2.0, r.y + r.h * 0.27, ns, if sunk { rgb(255, 120, 110) } else { WHITE });
    // hit pips
    let n = v.kind.len();
    let busy = rt || sunk || v.reload > 0;
    let ps = (r.h * if busy { 0.15 } else { 0.2 }).min(r.w / (n as f32 + 2.0));
    let px = r.x + (r.w - n as f32 * (ps + 2.0)) / 2.0;
    for i in 0..n {
        let c = if v.damage & (1 << i) != 0 { rgb(230, 40, 40) } else { rgb(200, 215, 230) };
        draw_rectangle(px + i as f32 * (ps + 2.0), r.y + r.h * if busy { 0.5 } else { 0.6 }, ps, ps, c);
    }
    let by = r.y + r.h * 0.82;
    let ss = (r.h * 0.22).clamp(10.0, 16.0 * k);
    if sunk {
        text_c("SUNK", r.x + r.w / 2.0, by, ss, rgb(255, 120, 110));
    } else if v.reload > 0 {
        text_c(&format!("LOADS {}", v.reload), r.x + r.w / 2.0, by, ss * 0.9, rgb(255, 190, 90));
    } else if rt {
        let cd = v.kind.weapon().cooldown_ms() as f32;
        let remain = v.fire_ready.saturating_sub(srv_now) as f32;
        if remain > 0.0 {
            let frac = (1.0 - remain / cd).clamp(0.0, 1.0);
            let bw = r.w * 0.84;
            draw_rectangle(r.x + r.w * 0.08, by - 4.0, bw, 8.0, Color::new(1.0, 1.0, 1.0, 0.15));
            draw_rectangle(r.x + r.w * 0.08, by - 4.0, bw * frac, 8.0, lerp_c(rgb(255, 150, 40), rgb(255, 230, 90), frac));
        } else {
            let p = 0.65 + 0.35 * (time as f32 * 2.0).sin();
            draw_rectangle(r.x + r.w * 0.08, by - 7.0, r.w * 0.84, 14.0, Color::new(0.3, 1.0, 0.5, 0.2 * p));
            text_c("READY", r.x + r.w / 2.0, by, ss * 0.9, rgb(120, 255, 160));
        }
    }
}

fn wrap_text(s: &str, x: f32, y: f32, max_w: f32, size: f32, col: Color) {
    let mut line = String::new();
    let mut yy = y;
    for word in s.split_whitespace() {
        let trial = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if measure(&trial, size).width > max_w && !line.is_empty() {
            label(&line, x, yy, size, col);
            yy += size * 1.25;
            line = word.to_string();
        } else {
            line = trial;
        }
    }
    if !line.is_empty() {
        label(&line, x, yy, size, col);
    }
}

fn draw_grid(br: &BoardRect, th: &Theme, title: &str, enemy: bool) {
    let pad = br.cell * 0.28;
    let full = br.full();
    fill_round(full.x - pad + 3.0, full.y - pad + 5.0, full.w + 2.0 * pad, full.h + 2.0 * pad, 14.0, Color::new(0.0, 0.0, 0.0, 0.35));
    fill_round(full.x - pad, full.y - pad, full.w + 2.0 * pad, full.h + 2.0 * pad, 14.0, if enemy { lerp_c(th.frame, rgb(120, 20, 20), 0.35) } else { th.frame });
    let tsz = (br.hdr * 0.95).max(12.0);
    text_l(title, br.x + br.lab, br.y + br.hdr * 0.55, tsz, th.text);
    for y in 0..10 {
        for x in 0..10 {
            let c = if (x + y) % 2 == 0 { th.cell } else { th.cell_alt };
            draw_rectangle(br.origin.x + x as f32 * br.cell, br.origin.y + y as f32 * br.cell, br.cell + 0.5, br.cell + 0.5, c);
        }
    }
    for i in 0..=10 {
        let o = i as f32 * br.cell;
        draw_line(br.origin.x + o, br.origin.y, br.origin.x + o, br.origin.y + br.cell * 10.0, 1.0, th.line);
        draw_line(br.origin.x, br.origin.y + o, br.origin.x + br.cell * 10.0, br.origin.y + o, 1.0, th.line);
    }
    let ls = (br.lab * 0.78).max(11.0);
    for i in 0..10 {
        let letter = (b'A' + i as u8) as char;
        text_c(&letter.to_string(), br.origin.x + (i as f32 + 0.5) * br.cell, br.origin.y - br.lab * 0.45, ls, th.dim);
        text_c(&(i + 1).to_string(), br.origin.x - br.lab * 0.5, br.origin.y + (i as f32 + 0.5) * br.cell, ls, th.dim);
    }
}
