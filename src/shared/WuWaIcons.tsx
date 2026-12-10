import type { CSSProperties } from "react";
import type { EchoCost, EchoFarmSource, Element, SubstatKind, WeaponType } from "./ipc";

export const ELEMENT_COLORS: Readonly<Record<Element, string>> = {
  Spectro: "#f3cf6b",
  Havoc: "#d467b8",
  Glacio: "#67d4f4",
  Fusion: "#f07454",
  Electro: "#a87ef7",
  Aero: "#58d6ae",
};

export interface ElementIconProps {
  element: Element;
  size?: number;
  className?: string;
}

export interface WeaponTypeIconProps {
  weaponType: WeaponType | string;
  size?: number;
  className?: string;
}

export interface SubstatIconProps {
  kind: SubstatKind;
  size?: number;
  className?: string;
}

export interface FarmSourceIconProps {
  source: EchoFarmSource;
  size?: number;
  className?: string;
}

export type NavIconKind =
  | "box"
  | "teams"
  | "plan"
  | "combat"
  | "settings"
  | "scan"
  | "video"
  | "sparkles"
  | "lock"
  | "unlock"
  | "overlay"
  | "folder";

export interface NavIconProps {
  kind: NavIconKind;
  size?: number;
  className?: string;
}

export interface RarityBadgeProps {
  rarity: number;
  compact?: boolean;
  className?: string;
}

export interface EchoCostBadgeProps {
  cost: EchoCost | number;
  className?: string;
}

function joinClasses(...parts: Array<string | false | null | undefined>): string {
  return parts.filter(Boolean).join(" ");
}

function normalizeWeaponType(raw: string): WeaponType | null {
  const key = raw.trim().toLowerCase();
  switch (key) {
    case "broadblade":
      return "Broadblade";
    case "sword":
      return "Sword";
    case "pistols":
    case "pistol":
      return "Pistols";
    case "gauntlets":
    case "gauntlet":
      return "Gauntlets";
    case "rectifier":
      return "Rectifier";
    default:
      return null;
  }
}

function normalizeEchoCost(cost: EchoCost | number): 4 | 3 | 1 {
  if (cost === "Cost4" || cost === 4) {
    return 4;
  }
  if (cost === "Cost3" || cost === 3) {
    return 3;
  }
  return 1;
}

export function ElementIcon({ element, size = 16, className }: ElementIconProps) {
  const color = ELEMENT_COLORS[element];
  const style: CSSProperties = { color };
  const classes = joinClasses(
    "wuwa-icon",
    `wuwa-icon--element-${element.toLowerCase()}`,
    className,
  );

  return (
    <svg
      viewBox="0 0 24 24"
      width={size}
      height={size}
      fill="none"
      aria-hidden="true"
      className={classes}
      style={style}
      data-icon={`element-${element.toLowerCase()}`}
    >
      {element === "Spectro" && (
        <>
          <path
            d="M12 2L14.2 8.4L19.1 4.9L15.6 9.8L22 12L15.6 14.2L19.1 19.1L14.2 15.6L12 22L9.8 15.6L4.9 19.1L8.4 14.2L2 12L8.4 9.8L4.9 4.9L9.8 8.4L12 2Z"
            fill="currentColor"
            fillOpacity="0.22"
            stroke="currentColor"
            strokeWidth="1.5"
            strokeLinejoin="round"
          />
          <path d="M12 7.2L14.8 12L12 16.8L9.2 12L12 7.2Z" fill="currentColor" />
        </>
      )}
      {element === "Havoc" && (
        <>
          <path
            d="M15.8 3.6A8.6 8.6 0 1 0 20.4 15.8A6.7 6.7 0 1 1 15.8 3.6Z"
            fill="currentColor"
            fillOpacity="0.24"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinejoin="round"
          />
          <path
            d="M15.4 6.2L16.7 9.3L19.8 10.6L16.7 11.9L15.4 15L14.1 11.9L11 10.6L14.1 9.3L15.4 6.2Z"
            fill="currentColor"
          />
        </>
      )}
      {element === "Glacio" && (
        <>
          <path
            d="M12 2.5V21.5M3.8 7.25L20.2 16.75M20.2 7.25L3.8 16.75"
            stroke="currentColor"
            strokeWidth="1.65"
            strokeLinecap="round"
          />
          <path
            d="M9.7 4.8L12 6.8L14.3 4.8M9.7 19.2L12 17.2L14.3 19.2M5.2 10.4L7.7 9.5L7.1 6.9M18.8 13.6L16.3 14.5L16.9 17.1M16.9 6.9L16.3 9.5L18.8 10.4M7.1 17.1L7.7 14.5L5.2 13.6"
            stroke="currentColor"
            strokeWidth="1.4"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <polygon
            points="12,9.2 14.4,10.6 14.4,13.4 12,14.8 9.6,13.4 9.6,10.6"
            fill="currentColor"
          />
        </>
      )}
      {element === "Fusion" && (
        <>
          <path
            d="M12.3 2.5C15.9 6.1 19 9.5 19 13.7C19 17.8 15.9 21 12 21C8.1 21 5 17.8 5 13.7C5 10.9 6.5 8.5 8.5 6.4C8.4 8.3 9.2 9.4 10.2 9.8C9.8 7.1 10.7 4.4 12.3 2.5Z"
            fill="currentColor"
            fillOpacity="0.22"
            stroke="currentColor"
            strokeWidth="1.65"
            strokeLinejoin="round"
          />
          <path
            d="M12.2 11.2C14 13.1 15 14.6 15 16.2C15 17.9 13.7 19.2 12 19.2C10.3 19.2 9 17.9 9 16.2C9 14.9 9.7 13.7 10.7 12.7C10.9 13.6 11.4 14 11.9 14.1C11.7 13.1 11.8 12.1 12.2 11.2Z"
            fill="currentColor"
          />
        </>
      )}
      {element === "Electro" && (
        <>
          <polygon
            points="12,2.4 21,12 12,21.6 3,12"
            fill="currentColor"
            fillOpacity="0.18"
            stroke="currentColor"
            strokeWidth="1.5"
            strokeLinejoin="round"
          />
          <path
            d="M13.6 5.4L8.2 12.6H12.2L10.4 18.6L15.8 11.4H11.8L13.6 5.4Z"
            fill="currentColor"
          />
        </>
      )}
      {element === "Aero" && (
        <>
          <path
            d="M4.2 14.8C4.8 9.2 9.7 4.8 16.8 4.4C19.6 4.2 20.6 5.9 19.8 8.4C18.5 12.5 14.6 15.8 9.8 16.4C7.5 16.7 5.8 16 4.2 14.8Z"
            fill="currentColor"
            fillOpacity="0.2"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinejoin="round"
          />
          <path
            d="M4.2 19.2C8.4 19.4 13.2 18.6 17.5 15.8C19.1 14.7 20.1 13.1 20.4 11.4"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinecap="round"
          />
          <path
            d="M8.6 12.6C10.5 10.6 13.2 9.1 16.2 8.4"
            stroke="currentColor"
            strokeWidth="1.5"
            strokeLinecap="round"
          />
        </>
      )}
    </svg>
  );
}

export function WeaponTypeIcon({ weaponType, size = 16, className }: WeaponTypeIconProps) {
  const normalized = normalizeWeaponType(weaponType);
  const slug = (normalized ?? "unknown").toLowerCase();

  return (
    <svg
      viewBox="0 0 24 24"
      width={size}
      height={size}
      fill="none"
      aria-hidden="true"
      className={joinClasses("wuwa-icon", `wuwa-icon--weapon-${slug}`, className)}
      data-icon={`weapon-${slug}`}
    >
      {normalized === "Broadblade" && (
        <>
          <path
            d="M19.8 3.2L15 4.2L6.8 12.4L11.6 17.2L19.8 9L20.8 4.2L19.8 3.2Z"
            fill="currentColor"
            fillOpacity="0.22"
            stroke="currentColor"
            strokeWidth="1.65"
            strokeLinejoin="round"
          />
          <path
            d="M10.4 13.6L16.6 7.4M5.4 11.4L12.6 18.6M7.4 16.6L4 20M3.2 19.2L4.8 20.8"
            stroke="currentColor"
            strokeWidth="1.7"
            strokeLinecap="round"
          />
        </>
      )}
      {normalized === "Sword" && (
        <>
          <path
            d="M20.2 3.8L17.4 4.4L8.2 13.6L10.4 15.8L19.6 6.6L20.2 3.8Z"
            fill="currentColor"
            fillOpacity="0.22"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinejoin="round"
          />
          <path
            d="M6.8 12.2L11.8 17.2M8.2 15.8L4.2 19.8"
            stroke="currentColor"
            strokeWidth="1.75"
            strokeLinecap="round"
          />
          <circle cx="4.2" cy="19.8" r="1.2" fill="currentColor" />
        </>
      )}
      {normalized === "Pistols" && (
        <>
          <path
            d="M3.5 7.5H19.5V10.8H14.2L12.5 13.4H9.4L8.1 19.2H4.7L6.1 11.4H3.5V7.5Z"
            fill="currentColor"
            fillOpacity="0.22"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinejoin="round"
          />
          <path
            d="M9.6 11.2V13.3H12.2M16.5 7.5V5.8H19.5"
            stroke="currentColor"
            strokeWidth="1.5"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </>
      )}
      {normalized === "Gauntlets" && (
        <>
          <path
            d="M5.5 10.5V7.8C5.5 6.8 6.3 6 7.3 6H8.6V9.2M8.6 6.8C8.6 5.8 9.4 5 10.4 5H11.8V9.2M11.8 6.4C11.8 5.4 12.6 4.6 13.6 4.6H15V9.4M15 6.8C15 5.9 15.8 5.2 16.7 5.2H17.8C18.6 5.2 19.2 5.9 19.2 6.8V13.4C19.2 16.4 16.8 18.8 13.8 18.8H10.4C7.7 18.8 5.5 16.6 5.5 13.9V10.5Z"
            fill="currentColor"
            fillOpacity="0.2"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinejoin="round"
          />
          <path
            d="M7.8 19.2H16.4M8.5 13.5H15.8"
            stroke="currentColor"
            strokeWidth="1.65"
            strokeLinecap="round"
          />
        </>
      )}
      {normalized === "Rectifier" && (
        <>
          <polygon
            points="12,5.6 16.4,12 12,18.4 7.6,12"
            fill="currentColor"
            fillOpacity="0.24"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinejoin="round"
          />
          <ellipse
            cx="12"
            cy="12"
            rx="9.2"
            ry="4.2"
            transform="rotate(-32 12 12)"
            stroke="currentColor"
            strokeWidth="1.45"
          />
          <circle cx="12" cy="12" r="1.7" fill="currentColor" />
        </>
      )}
      {normalized === null && (
        <polygon
          points="12,4 20,12 12,20 4,12"
          fill="currentColor"
          fillOpacity="0.2"
          stroke="currentColor"
          strokeWidth="1.6"
          strokeLinejoin="round"
        />
      )}
    </svg>
  );
}

export function SubstatIcon({ kind, size = 16, className }: SubstatIconProps) {
  const slug = kind.toLowerCase();

  return (
    <svg
      viewBox="0 0 24 24"
      width={size}
      height={size}
      fill="none"
      aria-hidden="true"
      className={joinClasses("wuwa-icon", `wuwa-icon--substat-${slug}`, className)}
      data-icon={`substat-${slug}`}
    >
      {kind === "CritRate" && (
        <>
          <circle cx="12" cy="12" r="6.8" stroke="currentColor" strokeWidth="1.7" />
          <path
            d="M12 2.6V6.2M12 17.8V21.4M2.6 12H6.2M17.8 12H21.4"
            stroke="currentColor"
            strokeWidth="1.7"
            strokeLinecap="round"
          />
          <circle cx="12" cy="12" r="2" fill="currentColor" />
        </>
      )}
      {kind === "CritDmg" && (
        <>
          <path
            d="M12 2.4L14.5 9.5L21.6 12L14.5 14.5L12 21.6L9.5 14.5L2.4 12L9.5 9.5L12 2.4Z"
            fill="currentColor"
            fillOpacity="0.22"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinejoin="round"
          />
          <path
            d="M5.4 5.4L7.4 7.4M18.6 5.4L16.6 7.4M5.4 18.6L7.4 16.6M18.6 18.6L16.6 16.6"
            stroke="currentColor"
            strokeWidth="1.5"
            strokeLinecap="round"
          />
        </>
      )}
      {kind === "AtkPct" && (
        <>
          <path
            d="M18.8 3.6L15.4 4.4L7.4 12.4L10.6 15.6L18.6 7.6L18.8 3.6Z"
            fill="currentColor"
            fillOpacity="0.22"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinejoin="round"
          />
          <path
            d="M6.2 11.2L11.8 16.8M7.6 15.4L4.4 18.6M15.8 19.6L19.6 15.8"
            stroke="currentColor"
            strokeWidth="1.65"
            strokeLinecap="round"
          />
          <circle cx="16.2" cy="16.2" r="1.1" fill="currentColor" />
          <circle cx="19.3" cy="19.3" r="1.1" fill="currentColor" />
        </>
      )}
      {kind === "FlatAtk" && (
        <>
          <path
            d="M12 3L15.2 14.2H8.8L12 3Z"
            fill="currentColor"
            fillOpacity="0.22"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinejoin="round"
          />
          <path
            d="M7.5 14.5H16.5M12 14.5V20.8M10.2 20.8H13.8"
            stroke="currentColor"
            strokeWidth="1.7"
            strokeLinecap="round"
          />
        </>
      )}
      {kind === "HpPct" && (
        <>
          <path
            d="M12 20.2L4.6 13.1C2.8 11.3 2.8 8.3 4.6 6.5C6.4 4.7 9.2 4.8 11 6.6L12 7.7L13 6.6C14.8 4.8 17.6 4.7 19.4 6.5C21.2 8.3 21.2 11.3 19.4 13.1L12 20.2Z"
            fill="currentColor"
            fillOpacity="0.2"
            stroke="currentColor"
            strokeWidth="1.65"
            strokeLinejoin="round"
          />
          <path
            d="M12 9.4V14.6M9.4 12H14.6"
            stroke="currentColor"
            strokeWidth="1.7"
            strokeLinecap="round"
          />
        </>
      )}
      {kind === "FlatHp" && (
        <>
          <rect
            x="4.2"
            y="4.2"
            width="15.6"
            height="15.6"
            rx="4"
            fill="currentColor"
            fillOpacity="0.16"
            stroke="currentColor"
            strokeWidth="1.6"
          />
          <path d="M12 8V16M8 12H16" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />
        </>
      )}
      {kind === "DefPct" && (
        <>
          <path
            d="M12 2.8L19.4 5.8V11.8C19.4 16.4 16.2 19.8 12 21.4C7.8 19.8 4.6 16.4 4.6 11.8V5.8L12 2.8Z"
            fill="currentColor"
            fillOpacity="0.2"
            stroke="currentColor"
            strokeWidth="1.65"
            strokeLinejoin="round"
          />
          <path
            d="M8.8 11.8L12 9.2L15.2 11.8M9.6 15L12 13.1L14.4 15"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </>
      )}
      {kind === "FlatDef" && (
        <path
          d="M12 3.2L19 6.1V11.6C19 16.1 16 19.4 12 21C8 19.4 5 16.1 5 11.6V6.1L12 3.2Z"
          fill="currentColor"
          fillOpacity="0.16"
          stroke="currentColor"
          strokeWidth="1.7"
          strokeLinejoin="round"
        />
      )}
      {kind === "EnergyRegen" && (
        <>
          <path
            d="M18.8 8.2A7.8 7.8 0 1 0 19.5 14.2"
            stroke="currentColor"
            strokeWidth="1.65"
            strokeLinecap="round"
          />
          <path
            d="M19.4 4.6V8.6H15.4"
            stroke="currentColor"
            strokeWidth="1.65"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <path
            d="M12.8 7.2L9.2 12.6H12.2L11.2 16.8L14.8 11.4H11.8L12.8 7.2Z"
            fill="currentColor"
          />
        </>
      )}
      {kind === "BasicDmgPct" && (
        <>
          <path
            d="M4.2 18.8C7.6 12.8 12.6 7.8 19.6 4.4"
            stroke="currentColor"
            strokeWidth="1.9"
            strokeLinecap="round"
          />
          <path
            d="M6.8 20.2C10.4 15.6 14.6 11.8 20.2 9.2"
            stroke="currentColor"
            strokeWidth="1.5"
            strokeLinecap="round"
            opacity="0.72"
          />
          <path
            d="M16 4.2L20 4.2L18.4 7.8"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </>
      )}
      {kind === "HeavyDmgPct" && (
        <>
          <path
            d="M6.2 5.4L12 11.2L17.8 5.4M5.4 11.2L12 17.8L18.6 11.2"
            stroke="currentColor"
            strokeWidth="1.95"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <path d="M5.4 20.4H18.6" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" />
        </>
      )}
      {kind === "SkillDmgPct" && (
        <>
          <polygon
            points="12,3 19.6,7.4 19.6,16.6 12,21 4.4,16.6 4.4,7.4"
            fill="currentColor"
            fillOpacity="0.16"
            stroke="currentColor"
            strokeWidth="1.65"
            strokeLinejoin="round"
          />
          <polygon points="12,7.6 16.4,12 12,16.4 7.6,12" fill="currentColor" />
        </>
      )}
      {kind === "LiberationDmgPct" && (
        <>
          <path
            d="M4.2 17.4L6.6 8.4L10.4 12.6L12 5.2L13.6 12.6L17.4 8.4L19.8 17.4H4.2Z"
            fill="currentColor"
            fillOpacity="0.22"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinejoin="round"
          />
          <path d="M5.4 20.2H18.6" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" />
        </>
      )}
    </svg>
  );
}

export function FarmSourceIcon({ source, size = 16, className }: FarmSourceIconProps) {
  return (
    <svg
      viewBox="0 0 24 24"
      width={size}
      height={size}
      fill="none"
      aria-hidden="true"
      className={joinClasses("wuwa-icon", `wuwa-icon--source-${source}`, className)}
      data-icon={`source-${source}`}
    >
      {source === "nightmare_nest" && (
        <>
          <path
            d="M15.4 3.4A7.6 7.6 0 1 0 19.6 14.2A5.8 5.8 0 1 1 15.4 3.4Z"
            fill="currentColor"
            fillOpacity="0.22"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinejoin="round"
          />
          <path
            d="M5.2 17.8C7.6 20.1 16.4 20.1 18.8 17.8M7.6 20.6H16.4"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinecap="round"
          />
        </>
      )}
      {source === "nightmare_boss" && (
        <>
          <path
            d="M4.8 6.4L7.8 10.6L12 5.2L16.2 10.6L19.2 6.4L17.8 16.8L12 20.4L6.2 16.8L4.8 6.4Z"
            fill="currentColor"
            fillOpacity="0.22"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinejoin="round"
          />
          <circle cx="9.6" cy="13.8" r="1.15" fill="currentColor" />
          <circle cx="14.4" cy="13.8" r="1.15" fill="currentColor" />
        </>
      )}
      {source === "tacet_field_or_gateways" && (
        <>
          <polygon
            points="12,2.8 21.2,12 12,21.2 2.8,12"
            fill="currentColor"
            fillOpacity="0.16"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinejoin="round"
          />
          <path
            d="M6.8 12H9.2L10.8 8.8L13.2 15.2L14.8 12H17.2"
            stroke="currentColor"
            strokeWidth="1.7"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </>
      )}
      {source === "overworld_route" && (
        <>
          <circle cx="12" cy="12" r="8.6" stroke="currentColor" strokeWidth="1.6" />
          <polygon
            points="15.8,8.2 13.6,13.6 8.2,15.8 10.4,10.4"
            fill="currentColor"
            fillOpacity="0.25"
            stroke="currentColor"
            strokeWidth="1.5"
            strokeLinejoin="round"
          />
          <circle cx="12" cy="12" r="1.1" fill="currentColor" />
        </>
      )}
    </svg>
  );
}

export function NavIcon({ kind, size = 16, className }: NavIconProps) {
  return (
    <svg
      viewBox="0 0 24 24"
      width={size}
      height={size}
      fill="none"
      aria-hidden="true"
      className={joinClasses("wuwa-icon", `wuwa-icon--nav-${kind}`, className)}
      data-icon={`nav-${kind}`}
    >
      {kind === "box" && (
        <>
          <path
            d="M12 3L20 7.4V16.6L12 21L4 16.6V7.4L12 3Z"
            stroke="currentColor"
            strokeWidth="1.7"
            strokeLinejoin="round"
          />
          <path
            d="M4 7.4L12 11.8L20 7.4M12 11.8V21"
            stroke="currentColor"
            strokeWidth="1.7"
            strokeLinejoin="round"
          />
        </>
      )}
      {kind === "teams" && (
        <>
          <circle cx="12" cy="8" r="3" stroke="currentColor" strokeWidth="1.7" />
          <path
            d="M6.8 19.2C6.8 16.2 9.1 14.2 12 14.2C14.9 14.2 17.2 16.2 17.2 19.2"
            stroke="currentColor"
            strokeWidth="1.7"
            strokeLinecap="round"
          />
          <circle cx="5.6" cy="10.2" r="2.1" stroke="currentColor" strokeWidth="1.5" />
          <circle cx="18.4" cy="10.2" r="2.1" stroke="currentColor" strokeWidth="1.5" />
          <path
            d="M2.6 18.4C2.9 16.4 4.1 15.2 5.8 15M21.4 18.4C21.1 16.4 19.9 15.2 18.2 15"
            stroke="currentColor"
            strokeWidth="1.5"
            strokeLinecap="round"
          />
        </>
      )}
      {kind === "plan" && (
        <>
          <rect x="4" y="4" width="16" height="16" rx="3" stroke="currentColor" strokeWidth="1.7" />
          <path
            d="M8 9.2H16M8 13H13.5M8 16.8H11.5"
            stroke="currentColor"
            strokeWidth="1.7"
            strokeLinecap="round"
          />
        </>
      )}
      {kind === "combat" && (
        <>
          <path
            d="M5 19L15.4 8.6M19 5L14.2 5.8L18.2 9.8L19 5Z"
            stroke="currentColor"
            strokeWidth="1.7"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <path
            d="M19 19L8.6 8.6M5 5L9.8 5.8L5.8 9.8L5 5Z"
            stroke="currentColor"
            strokeWidth="1.7"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </>
      )}
      {kind === "settings" && (
        <>
          <circle cx="12" cy="12" r="3.2" stroke="currentColor" strokeWidth="1.7" />
          <path
            d="M12 3.2V5.6M12 18.4V20.8M3.2 12H5.6M18.4 12H20.8M5.8 5.8L7.5 7.5M16.5 16.5L18.2 18.2M18.2 5.8L16.5 7.5M7.5 16.5L5.8 18.2"
            stroke="currentColor"
            strokeWidth="1.75"
            strokeLinecap="round"
          />
        </>
      )}
      {kind === "scan" && (
        <>
          <path
            d="M4 8.2V5.4C4 4.6 4.6 4 5.4 4H8.2M15.8 4H18.6C19.4 4 20 4.6 20 5.4V8.2M20 15.8V18.6C20 19.4 19.4 20 18.6 20H15.8M8.2 20H5.4C4.6 20 4 19.4 4 18.6V15.8"
            stroke="currentColor"
            strokeWidth="1.75"
            strokeLinecap="round"
          />
          <path d="M5.5 12H18.5" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" />
        </>
      )}
      {kind === "video" && (
        <>
          <rect
            x="3.2"
            y="6"
            width="13.2"
            height="12"
            rx="2.4"
            stroke="currentColor"
            strokeWidth="1.7"
          />
          <path
            d="M16.4 10.2L20.8 7.6V16.4L16.4 13.8V10.2Z"
            stroke="currentColor"
            strokeWidth="1.7"
            strokeLinejoin="round"
          />
        </>
      )}
      {kind === "sparkles" && (
        <>
          <path
            d="M11 3.4L12.7 8.3L17.6 10L12.7 11.7L11 16.6L9.3 11.7L4.4 10L9.3 8.3L11 3.4Z"
            fill="currentColor"
            fillOpacity="0.2"
            stroke="currentColor"
            strokeWidth="1.55"
            strokeLinejoin="round"
          />
          <path
            d="M17.8 14.4L18.6 16.8L21 17.6L18.6 18.4L17.8 20.8L17 18.4L14.6 17.6L17 16.8L17.8 14.4Z"
            fill="currentColor"
          />
        </>
      )}
      {kind === "lock" && (
        <>
          <rect
            x="5.2"
            y="10.4"
            width="13.6"
            height="9.8"
            rx="2.4"
            stroke="currentColor"
            strokeWidth="1.7"
          />
          <path
            d="M8.2 10.4V7.8A3.8 3.8 0 0 1 15.8 7.8V10.4"
            stroke="currentColor"
            strokeWidth="1.7"
            strokeLinecap="round"
          />
          <circle cx="12" cy="15.2" r="1.2" fill="currentColor" />
        </>
      )}
      {kind === "unlock" && (
        <>
          <rect
            x="5.2"
            y="10.4"
            width="13.6"
            height="9.8"
            rx="2.4"
            stroke="currentColor"
            strokeWidth="1.7"
          />
          <path
            d="M8.2 10.4V7.8A3.8 3.8 0 0 1 15.2 6"
            stroke="currentColor"
            strokeWidth="1.7"
            strokeLinecap="round"
          />
          <circle cx="12" cy="15.2" r="1.2" fill="currentColor" />
        </>
      )}
      {kind === "overlay" && (
        <>
          <rect
            x="3.5"
            y="4.5"
            width="17"
            height="12.5"
            rx="2.2"
            stroke="currentColor"
            strokeWidth="1.7"
          />
          <rect
            x="11.5"
            y="8.2"
            width="6.5"
            height="5.2"
            rx="1.2"
            fill="currentColor"
            fillOpacity="0.25"
            stroke="currentColor"
            strokeWidth="1.4"
          />
          <path d="M8.5 20H15.5" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" />
        </>
      )}
      {kind === "folder" && (
        <path
          d="M3.5 7.4C3.5 6.3 4.4 5.4 5.5 5.4H9.6L11.4 7.4H18.5C19.6 7.4 20.5 8.3 20.5 9.4V17C20.5 18.1 19.6 19 18.5 19H5.5C4.4 19 3.5 18.1 3.5 17V7.4Z"
          stroke="currentColor"
          strokeWidth="1.7"
          strokeLinejoin="round"
        />
      )}
    </svg>
  );
}

export function RarityBadge({ rarity, compact = false, className }: RarityBadgeProps) {
  const tier = Math.max(1, Math.min(5, Math.round(rarity)));

  return (
    <span
      className={joinClasses(
        "rarity-badge",
        `rarity-badge--${tier}`,
        compact && "rarity-badge--compact",
        className,
      )}
      data-rarity={tier}
    >
      {tier}★
    </span>
  );
}

export function EchoCostBadge({ cost, className }: EchoCostBadgeProps) {
  const numericCost = normalizeEchoCost(cost);

  return (
    <span
      className={joinClasses("cost-badge", `cost-badge--${numericCost}`, className)}
      data-cost={numericCost}
    >
      C{numericCost}
    </span>
  );
}
