# WuWa Helper

A **0-Touch** desktop companion, Echo/build optimizer, and combat rotation telemetry tool for *Wuthering Waves*, built with **Tauri v2 (Rust)** and **React / TypeScript**.

> **Anti-Cheat Safety Guarantee (0-Touch):** WuWa Helper **never** opens the game process, reads game memory (RAM), injects DLLs, hooks DirectX/Vulkan, modifies game files, intercepts network traffic, or sends synthetic inputs. All telemetry relies strictly on passive OS screen capture, read-only input logging, and an independent OS overlay window.

---

## Features (Current Status)

- **Echo Inventory & Importers (`Échos` — 3 Focused Sub-Views: `Mes Échos`, `Scan & Import`, `Tri & Data Merge`)**
  - Local SQLite persistence (`wuwa_helper.sqlite3` stored in your OS AppData folder).
  - **Scannable Element-Colored Echo Table:** WuWa element color coding across Sonata sets & Elemental DMG stats, **Crit roll highlighting & `Double Crit` badges**, substat completion pills (`5/5` vs `<5/5`), **interactive column sorting** (`Nom`, `Coût`, `Set Sonata`, `Substats`, `Double Crit`), **soft inline delete confirmation**, **centered modal Add/Edit 5-substat editor with searchable 71-Echo autocomplete combobox & exact official WuWa 5★ roll value selectors (all 13 substats)**, **1-click « Incomplets (< 5 substats) » fast-fix queue (`Enregistrer & Suivant →`)**, and **instant Search & Filters**.
  - **Unified 0-Touch Scan Hub (`Centre de Scan 0-Touch`):** 1-click access to Global `F10` / Passive Watch & Scan for Echoes + direct jump to the Resonator & Weapon scanner, with automatic **Dashboard `WDA_EXCLUDEFROMCAPTURE` anti-overlap guard**, `/0` / `IO. 10/0` / `1800/0` & `HP` recovery, **fuzzy Sonata/Echo name normalization across all 24 sets**, **automatic Cost inference from Main Stat**, exact-tier roll snapping, SQLite deduplication, and **in-game Overlay scan toast notifications**.
  - **Full Profile Backup & Restore (`wuwa_helper_profile_v1`)** for Echoes, Resonator Builds, Teams, Custom Patch Buffs, ToA Vigor Plan, and Capture/Overlay/Keyboard settings in one JSON file, plus Echo-only export/import (`wuwa_helper_v1`, with **1-click Sample JSON / Discord `/create` loaders & Copy JSON to clipboard**), official WuWa Discord Bot (`/create`) **text & multi-file drag-and-drop PNG/JPG/WebP batch image OCR** import, and flexible community JSON import (`WuWa_Inventory_Kamera` — **Echoes + Characters + Weapons in 1 click**, `FrequencyManager`).
  - **Smart Echo Triage & Best-Fit Resonator Matcher (Data Merge Advisor):** evaluates every Echo in your inventory against all **43 Resonators & 24 Sonata Sets**, classifies pieces into `Keep` / `Upgrade (+25)` / `Situational` / `Discard (Data Merge)` (respecting HP/DEF scalers like *Cartethyia* & *Mornye*, locked pieces, and hypergeometric tuning odds for `<5`-substat pieces), displays the **Top 3 Resonator fits**, and offers 1-click deletion for recyclable pieces.
- **Combinatorial Echo Optimizer, A/B Pull Comparator & Direct Calculator (`Optimiseur` — 3 Focused Sub-Views: `Meilleurs Échos`, `Armes & Séquences (A/B)`, `Calculateur Direct`)**
  - **Real Expected-DPS Mode (`DPS Réel`) & Pure Roll Value (`RV`) Mode:** searches your real inventory under `Cost ≤ 12`, **single (`5p`) or hybrid (`3p + 2p` / `2p + 2p`) Sonata Sets** (enforcing distinct Echo species names, e.g. *3p Dream of the Lost + 2p Sun-sinking Eclipse*), minimum Energy Regen threshold (accounting for Weapon & passive ER), and locked Resonator constraints (`4-3-3-1-1` and `4-4-1-1-1`), with exact Lv25 5★ fixed secondary flat stats (`+150`/`+100` Flat ATK, `+2280` Flat HP), Weapon `R1–R5`, and auto Sonata/Main-Slot passives.
  - **Final Stat Sheet, Crit Ratio Warnings & Substat Sensitivity:** displays full aggregated final stats (`ATK`/`HP`, `CR/CD`, `ER%`, `Elemental DMG%`, `Skill-Type DMG%`), flags Crit overcap/skew warnings, and computes exact **`+1` median roll `% DPS` sensitivity** on the #1 loadout (`Crit Rate` vs `Crit DMG` vs `ATK%/HP%` vs `Skill/Basic/Heavy/Lib DMG%`).
  - **Echo Roll Advisor (`+0/+5/+10/+15/+20 → +25`):** exact hypergeometric tuning probability calculator over the 13-substat pool (Double Crit %, ≥1 Crit %, ≥3 desired substats %, expected final Roll Value, remaining Premium Tuners & Gold Sealed Tubes cost, and `Roll / Risky / Trash` verdict).
  - **WuWa 2.x Meta Build Guide & 1-Click Preset:** per-Resonator scaling stat (`ATK`/`HP`), primary damage type, recommended layout (`4-3-3-1-1` vs `4-4-1-1-1`), ER target, BiS Sonata, and substats — plus **1-click « Équiper ce loadout »** directly onto the Resonator in SQLite.
  - **Weak-Link Analyzer & Expected Re-Farm DPS Gain:** ranks equipped pieces by Roll Value headroom and simulates replacing each slot with median (50%) and strong (75%) substat rolls.
- **Roster, 0-Touch Resonator/Weapon Scanner, Teams & ToA Vigor (`Persos & Équipes` — 3 Focused Sub-Views: `Mes Persos & Scan`, `Équipes & Simulateur`, `Planificateur ToA`)**
  - **0-Touch Passive Resonator & Weapon Scanner (Inventory Kamera-style, zero synthetic inputs):** browse your Resonator Overview & Weapon tabs (or Backpack Weapons) manually while WuWa Helper passively OCRs all **43 Resonators & 40 Weapons** (Level `1–90`, Syntonization Rank `R1–R5`, Sequence `S0–S6`, equipped weapon link), auto-merges into SQLite with Overlay toast confirmation, calibrable `resonator_panel` ROI & 1-click visual preview — plus 1-click **Full `WuWa_Inventory_Kamera` JSON import** (Characters + Weapons + Echoes).
  - Save your personal Resonator builds (level, Sequence `S0–S6`, weapon `R1–R5`, automatic count of locked Echoes) and 3-member teams locally in SQLite, or start in 1 click from **14 WuWa 2.x–3.1 Meta Team Templates** (*Jinhsi, Camellya, Carlotta, Phrolova, Cartethyia, Zani, Changli×Brant, Mono-Fusion Lupa, Augusta×Iuno, Galbrena×Qiuyuan, Aemeath×Mornye, Luuk Herssen×Lynae, Phrolova×Chisa, Jiyan*).
  - **Conflict-Free Team Echo Allocator:** optimizes all 3 team members simultaneously in priority order without ever assigning the same Echo twice, with 1-click atomic **"Équiper toute l'équipe"**.
  - **Tower of Adversity Vigor Planner (`30★ / 36★`):** assign saved teams across *Resonant* (`1–4V`), *Echoing* (`1–4V`), and *Hazard* (`5V` per floor) wings with live per-Resonator Vigor progress bars (`X / 10`), over-budget conflict detection, elemental resistance warnings, and SQLite/full-profile persistence.
  - **Built-in Outro Buff Presets (`Équipe entière` vs `Swap-Cancel`):** supports & sub-DPS across versions **1.0–3.1** (*Shorekeeper, Mornye, Lynae, Verina, Baizhi, Lupa, Iuno, Qiuyuan, Chisa, Rover (Aero), Sanhua, Zhezhi, Yinlin, Changli, Mortefi, Roccia, Cantarella, Phoebe, Ciaccona, Brant, Phrolova, Danjin, Jianxin, Taoqi, Yangyang*) carry their signature Outro buffs and automatically merge onto Slot 1 (Main DPS) in team simulations (toggleable), while respecting each Resonator's real scaling stat (`HP` for *Cartethyia*/*Shorekeeper*/*Baizhi*, `DEF` for *Mornye*/*Taoqi*/*Yuanwu*, `ATK` for standard DPS) and **Sequence `S0–S6` buffs**.
  - **Automatic Sonata Set (`2p/3p/5p`) & Main-Slot Echo Passives:** automatically evaluates active set bonuses across all **24 Sonata sets** (including 2.4–3.0 sets *Flaming Clawprint, Law of Harmony, Flamewing's Shadow, Thread of Severed Fate, Pact of Neonlight Leap, Halo of Starry Radiance, Rite of Gilded Revelation*, *Tidebreaking Courage*'s `≥250% ER` threshold, and distinct Echo species rules) plus **22 verified 4-cost/3-cost Main-Slot Echo passives** (*Lioness of Glory, The False Sovereign, Lady of the Sea, Corrosaurus, Reminiscence: Fleurdelys/Fenrico, Sentry Construct, Lorelei, Dragon of Dirge, Fallacy, Capitaneus*, and all *Nightmare* bosses).
  - Simulate full 3-character team rotations with **editable & saveable ToA/WhiWa Patch Buff & Token Presets** (`ATK%`, `Elemental DMG%`, `Skill/Lib DMG%`, `Amplification%`, `DEF Ignore%`, `RES Shred%`), per-member DPS share %, ER deficit alerts, and 3★ Clearability verdict.
  - **1-Click Telemetry Link:** send any simulated team's exact theoretical DPS, target rotation duration, floor, and 3 member names straight into `Télémétrie & Runs`.
- **Fair A/B Weapon & Sequence Pull Comparator (`Comparateur A/B & ToA`)**
  - Expanded v1 static catalog (WuWa **1.0 → 3.1**): **43 Resonators** (with build metadata & cumulative `S0–S6` Sequence bonuses), **40 Weapons (R1–R5, including `HP%`/`DEF%` weapons like *Defier's Thorn*, *Starfield Calibrator*, *Stellar Symphony*, *Guardian Sword*, 2.4–3.1 signatures, standard 5★ & 4★ ER staples)**, **24 Sonata Sets**, **6 Tower of Adversity Floors** (with numeric `stage_buffs` pre-filled & editable per patch + custom saved ToA/WhiWa patch presets).
  - Independently **re-optimizes your Echoes** for **Option A (`Weapon A R1–R5 + S0–S6`) vs Option B (`Weapon B R1–R5 + S0–S6`)** (answering *"Signature Weapon R1 vs Sequence S1/S2?"*, factoring in active Sonata Set bonuses, `≥250% ER` thresholds, and Main-Slot Echo passives).
  - Evaluates full team/solo rotations (including Amplification/Deepen, DEF Ignore, RES Shred, Negative Statuses) and checks **Tower of Adversity 3★ Clearability** against known floor HP pools.
- **0-Touch Combat Telemetry & Movable Customizable Live Overlay (`Runs ToA / WhiWa` — 3 Focused Sub-Views: `Rapport & Inputs`, `Historique & Comparateur`, `Réglages & Overlay`)**
  - **Automatic Windows Admin (UIPI) Detection:** warns clearly if WuWa Helper is not running elevated when capturing an Admin game.
  - **27-Screenshot Verified CV Pipeline, Multi-Monitor Targeting & 1-Click All-in-One Capture Health Check (`Diagnostic Tout-en-Un`):** resolves the *Wuthering Waves* host monitor via `MonitorFromWindow` (`Auto` / Window / Monitor, cached 3s, zero `OpenProcess`), supports **`16:9`** & **`21:9` Ultrawide** profiles with **1-click 4-zone Capture Health Check** (`Écran`, `Timer`, `Score WhiWa`, `Écho / Perso`), collapsible manual ROI calibration, **bezel-checked Boss HP bar** (0 false positives on dark menus), **keycap-badge Active Slot detection**, and **calibrated Concerto Energy circular gauge (`0%–100%`)**.
  - **Keyboard (AZERTY / QWERTY) + Mouse Long-Press (`HeavyAttack`) + Gamepad (Windows XInput) 0-Touch Polling:** passive read-only `GetAsyncKeyState` + `XInputGetState` polling (`Basic`, **`Heavy` 320ms hold**, `Skill`, `Liberation`, `Echo`, `Dodge`, `Jump`, `Swap 1/2/3`) for Xbox / DualSense via Steam Input with zero hooks or synthetic inputs.
  - **Customizable Global Hotkeys (saved in SQLite, re-registered live):** default `F7` Start/Stop Live Run · `F8` Toggle Overlay · `F9` Unlock/Lock Overlay Dragging (saves `(x, y)` position automatically) · `F10` Scan Current Screen Echo.
  - **Auto-Run Mode (ToA Boss, Multi-Wave & WhiWa):** pixel-calibrated 1080p Boss HP bar (`y: 0.049–0.064`), automatic start when `MM:SS:CC` or `MM:SS` stage countdown begins decrementing (with white/cyan color filtering rejecting colored combat damage numbers), continuous clock through the Escape/Leave menu, Wave-safe Boss-kill detection, Auto-Reset on Restart, and multi-frame anti-flaky Auto-Stop — plus **Whimpering Wastes Gold+White Score OCR (`Total Points`, wave-fraction & lavender-splash filtering, monotonic anti-spike guard)**, `SSS / SS / S / A / B` grading, points/sec pace & projected score.
  - **Customizable Live Overlay HUD (Full-Surface `F9` Drag):** live **Stage Timer (`MM:SS`)**, **Elapsed Time**, **WhiWa Score**, **Live Concerto % Pill (Outro-Ready highlight at `≥ 90%`)**, **Live Input Counter & Last Action**, **Echo/Roster Scan Toasts**, adjustable opacity (`45%–100%`), compact mode, and per-metric visibility toggles for 3★ Pace delta, Rolling DPS, Boss HP %, Rotation timer, Outro Buff countdown, and Active Slot (`P1–P3`).
  - **Post-Run « Build vs Skill » Diagnostic, Swap-First Field-Time, Wave Activity Charts, Captured Inputs/APM, Run Notes, Progression Trends, Markdown/CSV Export & 2-Run Comparator:** inline SVG Boss HP & DPS timeline for Boss stages OR **Combat Cadence (`Actions/s`) & WhiWa chart** for Wave/WhiWa stages, active character field-time ribbon (**authoritatively driven by captured `1/2/3` Swaps so combat VFX never skew uptime or rotation duration**), **captured inputs summary (`APM`, `Heavy`, `Jump`, `Swaps`) & chronological action timeline**, execution findings, filterable SQLite run history (`Tous / ToA / WhiWa` + search, **editable per-run Notes**, auto-scroll on Open & 1-click `.md`/`.csv` row exports), **long-term Progression Trends SVG chart**, side-by-side **Essai A vs Essai B** delta comparison, plus a cross-platform **Demo Simulation** button.
- **Streamlined 4-Tab Dashboard UX**: clean 4-tab layout (`Échos`, `Persos & Équipes`, `Optimiseur`, `Runs ToA / WhiWa`) with live tab counters, collapsible expert drawers, unified bottom-right toast notifications, collapsible 3-step **« Démarrage rapide »** onboarding guide, and **`Alt+1`–`Alt+4`** quick tab switching (AZERTY & QWERTY friendly).

---

## Setup & Installation

### Windows 10 / 11 (Primary Target)

1. **Prerequisites**
   - **Git** — [git-scm.com](https://git-scm.com/download/win)
   - **Node.js 20+** — [nodejs.org](https://nodejs.org/)
   - **Rust (`rustup`)** — [rustup.rs](https://rustup.rs/)
   - **Visual Studio C++ Build Tools** (required by Rust/MSVC on Windows): install [Build Tools for Visual Studio](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the **"Desktop development with C++"** workload selected.
   - *(WebView2 is already pre-installed on Windows 10/11.)*

2. **Clone & Run (Development Mode)**
   ```powershell
   git clone https://github.com/CrazzyBuilds/wuwa_helper.git
   cd wuwa_helper
   npm install
   npm run tauri dev
   ```
   The first launch compiles the Rust crates (takes ~1–2 minutes); subsequent starts are fast.

3. **Build a Windows Executable / Installer (`.exe` / `.msi`)**
   ```powershell
   npm run tauri build
   ```
   Bundles are generated in `target/release/bundle/` (NSIS `.exe` recommended — installs cleanly into `%LOCALAPPDATA%\WuWa Helper` in French/English; if customizing the WiX `.msi` destination path, point to a dedicated subfolder such as `...\WuWa Helper`).

---

### Linux (Development / Experimental)

1. **Prerequisites (Arch / Debian / Fedora)**
   - **Node.js 20+**, **Rust (`rustup` or `mise`)**
   - **Tauri v2 system libraries:** `webkit2gtk-4.1`, `gtk3`, `libayatana-appindicator` / `openssl`, `pkg-config`.
     - Arch Linux: `sudo pacman -S webkit2gtk-4.1 gtk3 base-devel`
     - Ubuntu/Debian: `sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev`

2. **Clone & Run**
   ```bash
   git clone https://github.com/CrazzyBuilds/wuwa_helper.git
   cd wuwa_helper
   npm install
   npm run tauri dev
   ```
   *(To preview only the React UI in a browser without the Rust backend: `npm run dev` on `http://localhost:5173`.)*

---

## How to Use

### 1. Import Your Echoes (`Inventaire & Import`)
You have three ways to populate your Echo inventory:
- **Manual Add:** Fill in the quick form (Name, Cost `4/3/1`, Sonata Set, Main Stat, Substats).
- **JSON Import:** Paste or load a `.json` file exported from `WuWa Helper`, `WuWa_Inventory_Kamera`, or `FrequencyManager`. Example community JSON format:
  ```json
  [
    {
      "name": "Jue",
      "cost": 4,
      "sonata": "Celestial Light",
      "mainStat": { "stat": "Crit. DMG", "value": "44%" },
      "subStats": [
        { "stat": "Crit. Rate", "value": "8.4%" },
        { "stat": "Crit. DMG", "value": "16.8%" },
        { "stat": "ATK%", "value": "9.4%" },
        { "stat": "Energy Regen", "value": "10.0%" }
      ]
    }
  ]
  ```
- **Discord Bot (`/create`) OCR Text:** Copy/paste OCR text extracted from an official Wuthering Waves Discord Bot build card (EN or FR, comma or dot decimals supported), review the parsed echoes, and click **"Importer ces échos"**.
- **Backup / Export:** Click **"Exporter JSON"** at any time to download a full backup snapshot (`wuwa_helper_v1`).

> **Where is my data stored?** Locally in SQLite (zero cloud / zero account):
> - **Windows:** `%APPDATA%\com.crazzybuilds.wuwa-helper\wuwa_helper.sqlite3`
> - **Linux:** `~/.local/share/com.crazzybuilds.wuwa-helper/wuwa_helper.sqlite3`

### 2. Optimize Your Echo Loadout (`Optimiseur d'Échos`)
1. Select your **Resonator** (sets the element and respects echoes locked by other characters).
2. Optionally enforce a **Sonata Set** (`2p` or `5p`) and a **Minimum ER Bonus %**.
3. Pick your **Desired Substats** (default: Crit Rate, Crit DMG, ATK%, Energy Regen) and click **"Optimiser les Échos"**.
4. Review the **Top Loadouts** (`Cost ≤ 12`), inspect the **« Maillon faible / Priorité de farm »** ranking, and click **"Estimer le gain DPS au re-farm"** to see expected DPS % gains per slot.

### 3. Compare Weapons A/B & Check ToA Clearability (`Comparateur A/B & ToA`)
1. Pick a **Resonator**, **Weapon A** (`R1–R5`), and **Weapon B** (`R1–R5`).
2. Set your **Target Rotation Duration** (e.g. `25s`), **Min Total ER %**, optional **Team Buffs** (Outro Amplification %, ATK% Buff, RES Shred %), and a **Tower of Adversity Floor**.
3. Click **"Comparer A vs B"** — the solver re-optimizes your Echo inventory separately for each weapon and displays the winner, exact **DPS Delta %**, ER deficit alerts, auto-picked Echo sets, and whether the build clears the 3★ DPS threshold.

### 4. Using the Movable Overlay & Global Hotkeys
- Set *Wuthering Waves* display mode to **Borderless Windowed** (*Fenêtré sans bordure*) — OS-level non-injected overlays cannot draw on top of Exclusive Fullscreen windows.
- **Global Hotkeys (Windows & Desktop — run PowerShell/app as Administrator if *Wuthering Waves* runs elevated due to UIPI):**
  - **`F7`** — Start / Stop a live telemetry run directly in-game.
  - **`F8`** — Show / Hide the overlay HUD.
  - **`F9`** — Unlock / Lock the overlay to drag it anywhere (including a second monitor); its `(x, y)` position is saved automatically in SQLite.
  - **`F10`** — Capture & OCR-scan the Echo details panel currently displayed on screen (supports both Backpack and Character Echo screens, with raw OCR preview).
- Open the **`Télémétrie & Runs`** tab to start/stop live capture on Windows or click **"Lancer Simulation Démo ToA"** to test the full timeline & "Build vs Skill" diagnostic immediately.

---

## Development & Verification Commands

```bash
# Validate static game datasets (data/v1/*.json)
node scripts/validate_static_data.mjs

# Frontend checks (TypeScript, Biome lint/format, Vitest, Vite build)
npm run typecheck
npm run lint
npm test
npm run build

# Rust workspace tests & strict Clippy
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

## Architecture

- `crates/wuwa-domain` — Pure Rust core (damage engine, Negative Statuses, stat aggregation, team rotation engine, combinatorial Echo optimizer, A/B weapon comparator, re-farm gain estimator).
- `crates/wuwa-data` — Versioned static game datasets (`data/v1/*.json`), community JSON / Discord OCR importers, and local SQLite persistence with versioned migrations.
- `crates/wuwa-capture` — Platform-abstracted 0-Touch traits (`FrameSource`, `InputSource`, `OcrEngine`) ready for Windows DXGI/Raw Input, video replay tests, and future Linux/gamepad adapters.
- `src-tauri` — Tauri v2 Composition Root (multi-window `dashboard` + `overlay`, typed IPC commands with SQLite settings & dynamic global shortcuts).
- `src` — React 19 + TypeScript frontend (Vite, Biome, Vitest).

## License

[MIT](LICENSE)
