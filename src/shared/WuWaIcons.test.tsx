import { render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import {
  ItemAssetIcon,
  LocalAssetsProvider,
  ResonatorAvatar,
  getResonatorMonogram,
} from "./LocalAssetsContext";
import {
  ELEMENT_COLORS,
  EchoCostBadge,
  ElementIcon,
  FarmSourceIcon,
  NavIcon,
  type NavIconKind,
  RarityBadge,
  SubstatIcon,
  WeaponTypeIcon,
} from "./WuWaIcons";
import type {
  CommandInvoker,
  EchoFarmSource,
  Element,
  LocalAssetsStatus,
  SubstatKind,
  WeaponType,
} from "./ipc";

const ALL_ELEMENTS: Element[] = ["Spectro", "Havoc", "Glacio", "Fusion", "Electro", "Aero"];
const ALL_WEAPON_TYPES: WeaponType[] = ["Broadblade", "Sword", "Pistols", "Gauntlets", "Rectifier"];
const ALL_SUBSTATS: SubstatKind[] = [
  "CritRate",
  "CritDmg",
  "AtkPct",
  "HpPct",
  "DefPct",
  "FlatAtk",
  "FlatHp",
  "FlatDef",
  "EnergyRegen",
  "BasicDmgPct",
  "HeavyDmgPct",
  "SkillDmgPct",
  "LiberationDmgPct",
];
const ALL_FARM_SOURCES: EchoFarmSource[] = [
  "nightmare_nest",
  "nightmare_boss",
  "tacet_field_or_gateways",
  "overworld_route",
];
const ALL_NAV_ICONS: NavIconKind[] = [
  "box",
  "teams",
  "plan",
  "combat",
  "settings",
  "scan",
  "video",
  "sparkles",
  "lock",
  "unlock",
  "overlay",
  "folder",
];

describe("Lot 36A WuWaIcons vector icon kit", () => {
  it("renders all 6 ElementIcon emblems with crisp 24x24 viewBox and element colors", () => {
    const seenMarkups = new Set<string>();
    for (const element of ALL_ELEMENTS) {
      const { container, unmount } = render(<ElementIcon element={element} size={20} />);
      const svg = container.querySelector("svg");
      expect(svg).not.toBeNull();
      expect(svg?.getAttribute("viewBox")).toBe("0 0 24 24");
      expect(svg?.getAttribute("aria-hidden")).toBe("true");
      expect(svg?.getAttribute("width")).toBe("20");
      expect(svg?.getAttribute("height")).toBe("20");
      expect(svg?.getAttribute("data-icon")).toBe(`element-${element.toLowerCase()}`);
      expect(svg?.style.color).not.toBe("");
      expect(ELEMENT_COLORS[element]).toMatch(/^#[0-9a-f]{6}$/i);
      expect(svg?.children.length).toBeGreaterThan(0);
      seenMarkups.add(svg?.innerHTML ?? "");
      unmount();
    }
    expect(seenMarkups.size).toBe(6);
  });

  it("renders all 5 WeaponTypeIcon silhouettes plus safe fallback", () => {
    const seenMarkups = new Set<string>();
    for (const weaponType of ALL_WEAPON_TYPES) {
      const { container, unmount } = render(<WeaponTypeIcon weaponType={weaponType} size={18} />);
      const svg = container.querySelector("svg");
      expect(svg).not.toBeNull();
      expect(svg?.getAttribute("viewBox")).toBe("0 0 24 24");
      expect(svg?.getAttribute("aria-hidden")).toBe("true");
      expect(svg?.getAttribute("data-icon")).toBe(`weapon-${weaponType.toLowerCase()}`);
      expect(svg?.children.length).toBeGreaterThan(0);
      seenMarkups.add(svg?.innerHTML ?? "");
      unmount();
    }
    expect(seenMarkups.size).toBe(5);

    const { container } = render(<WeaponTypeIcon weaponType="UnknownType" />);
    expect(container.querySelector("svg")?.getAttribute("data-icon")).toBe("weapon-unknown");
  });

  it("renders distinct SVGs for all 13 SubstatKind values", () => {
    const seenMarkups = new Set<string>();
    for (const kind of ALL_SUBSTATS) {
      const { container, unmount } = render(<SubstatIcon kind={kind} size={16} />);
      const svg = container.querySelector("svg");
      expect(svg).not.toBeNull();
      expect(svg?.getAttribute("viewBox")).toBe("0 0 24 24");
      expect(svg?.getAttribute("aria-hidden")).toBe("true");
      expect(svg?.children.length).toBeGreaterThan(0);
      seenMarkups.add(svg?.innerHTML ?? "");
      unmount();
    }
    expect(seenMarkups.size).toBe(13);
  });

  it("renders all 4 FarmSourceIcon and 12 NavIcon emblems", () => {
    const farmMarkups = new Set<string>();
    for (const source of ALL_FARM_SOURCES) {
      const { container, unmount } = render(<FarmSourceIcon source={source} />);
      const svg = container.querySelector("svg");
      expect(svg).not.toBeNull();
      expect(svg?.getAttribute("viewBox")).toBe("0 0 24 24");
      expect(svg?.children.length).toBeGreaterThan(0);
      farmMarkups.add(svg?.innerHTML ?? "");
      unmount();
    }
    expect(farmMarkups.size).toBe(4);

    const navMarkups = new Set<string>();
    for (const kind of ALL_NAV_ICONS) {
      const { container, unmount } = render(<NavIcon kind={kind} />);
      const svg = container.querySelector("svg");
      expect(svg).not.toBeNull();
      expect(svg?.getAttribute("viewBox")).toBe("0 0 24 24");
      expect(svg?.children.length).toBeGreaterThan(0);
      navMarkups.add(svg?.innerHTML ?? "");
      unmount();
    }
    expect(navMarkups.size).toBe(12);
  });

  it("renders RarityBadge (1★-5★ + compact) and EchoCostBadge (C4/C3/C1)", () => {
    const { container } = render(
      <div>
        <RarityBadge rarity={5} />
        <RarityBadge rarity={4} compact />
        <RarityBadge rarity={3} />
        <RarityBadge rarity={2} />
        <RarityBadge rarity={1} />
        <EchoCostBadge cost="Cost4" />
        <EchoCostBadge cost="Cost3" />
        <EchoCostBadge cost="Cost1" />
        <EchoCostBadge cost={4} />
      </div>,
    );

    expect(screen.getByText("5★")).toHaveClass("rarity-badge", "rarity-badge--5");
    expect(screen.getByText("4★")).toHaveClass(
      "rarity-badge",
      "rarity-badge--4",
      "rarity-badge--compact",
    );
    expect(screen.getByText("3★")).toHaveClass("rarity-badge--3");
    expect(screen.getByText("2★")).toHaveClass("rarity-badge--2");
    expect(screen.getByText("1★")).toHaveClass("rarity-badge--1");
    expect(container.querySelectorAll(".cost-badge--4")).toHaveLength(2);
    expect(screen.getByText("C3")).toHaveClass("cost-badge", "cost-badge--3");
    expect(screen.getByText("C1")).toHaveClass("cost-badge", "cost-badge--1");
  });
});

describe("Lot 36A LocalAssetsContext, ResonatorAvatar & ItemAssetIcon", () => {
  it("computes crisp 2-letter monograms and renders fallback medallion when no local asset exists", () => {
    expect(getResonatorMonogram("Phrolova", "phrolova")).toBe("PH");
    expect(getResonatorMonogram("Shorekeeper", "shorekeeper")).toBe("SK");
    expect(getResonatorMonogram("Qiuyuan", "qiuyuan")).toBe("QY");
    expect(getResonatorMonogram("Xiangli Yao", "xiangli_yao")).toBe("XY");

    const { container } = render(
      <div>
        <ResonatorAvatar
          resonatorId="phrolova"
          name="Phrolova"
          element="Havoc"
          rarity={5}
          size={40}
        />
        <ResonatorAvatar
          resonatorId="shorekeeper"
          name="Shorekeeper"
          element="Spectro"
          rarity={5}
        />
        <ResonatorAvatar resonatorId="sanhua" name="Sanhua" element="Glacio" rarity={4} />
      </div>,
    );

    expect(screen.getByText("PH")).toBeInTheDocument();
    expect(screen.getByText("SK")).toBeInTheDocument();
    expect(screen.getByText("SH")).toBeInTheDocument();
    expect(container.querySelectorAll(".wuwa-avatar-img")).toHaveLength(0);
    expect(container.querySelectorAll(".wuwa-avatar--rarity-5")).toHaveLength(2);
    expect(container.querySelectorAll(".wuwa-avatar--rarity-4")).toHaveLength(1);
    expect(container.querySelectorAll(".wuwa-avatar-pip svg")).toHaveLength(3);
  });

  it("lazily loads and caches local assets ONLY for discovered available_keys", async () => {
    const fakePngDataUrl = "data:image/png;base64,iVBORw0KGgo=";
    const fakeWeaponDataUrl = "data:image/webp;base64,UklGRhAA";

    const status: LocalAssetsStatus = {
      dir: "C:\\WuWaAssets",
      exists: true,
      counts: { resonators: 1, weapons: 1, echoes: 0, sonatas: 0 },
      available_keys: ["resonators/phrolova", "weapons/lethean_elegy"],
    };

    const readCalls: Array<[string, Record<string, unknown> | undefined]> = [];
    const invoker: CommandInvoker = async <T,>(cmd: string, args?: Record<string, unknown>) => {
      readCalls.push([cmd, args]);
      if (cmd === "get_local_assets_status") {
        return status as T;
      }
      if (cmd === "read_local_asset_data_url") {
        if (args?.category === "resonators" && args?.asset_id === "phrolova") {
          return fakePngDataUrl as T;
        }
        if (args?.category === "weapons" && args?.asset_id === "lethean_elegy") {
          return fakeWeaponDataUrl as T;
        }
        return null as T;
      }
      return null as T;
    };

    render(
      <LocalAssetsProvider invoker={invoker}>
        <ResonatorAvatar resonatorId="phrolova" name="Phrolova" element="Havoc" rarity={5} />
        <ResonatorAvatar resonatorId="phrolova" name="Phrolova" element="Havoc" rarity={5} />
        <ResonatorAvatar
          resonatorId="shorekeeper"
          name="Shorekeeper"
          element="Spectro"
          rarity={5}
        />
        <ItemAssetIcon
          category="weapons"
          itemId="lethean_elegy"
          alt="Lethean Elegy"
          fallback={<WeaponTypeIcon weaponType="Rectifier" />}
        />
        <ItemAssetIcon
          category="weapons"
          itemId="variation"
          alt="Variation"
          fallback={<WeaponTypeIcon weaponType="Rectifier" />}
        />
      </LocalAssetsProvider>,
    );

    await waitFor(() => {
      const imgs = screen.getAllByAltText("Phrolova");
      expect(imgs).toHaveLength(2);
      for (const img of imgs) {
        expect(img).toHaveClass("wuwa-avatar-img");
        expect(img).toHaveAttribute("src", fakePngDataUrl);
      }
    });

    const weaponImg = await screen.findByAltText("Lethean Elegy");
    expect(weaponImg).toHaveClass("wuwa-item-asset-img");
    expect(weaponImg).toHaveAttribute("src", fakeWeaponDataUrl);

    // Shorekeeper and Variation were NOT in available_keys -> fallback renders and no read IPC was called for them
    expect(screen.getByText("SK")).toBeInTheDocument();
    expect(screen.queryByAltText("Variation")).toBeNull();

    // Verify each available key was read at most once despite two Phrolova avatars mounted
    const assetReadCalls = readCalls.filter(([cmd]) => cmd === "read_local_asset_data_url");
    expect(assetReadCalls).toEqual([
      ["read_local_asset_data_url", { category: "resonators", asset_id: "phrolova" }],
      ["read_local_asset_data_url", { category: "weapons", asset_id: "lethean_elegy" }],
    ]);
  });
});
