import type { IThemeAppearance, ThemeDefinition, IThemeRGB } from 'librechat-data-provider';

/**
 * nobodywho theme, from the NobodyWho Design System ("Visual foundations" and "Iconography"):
 * light mode is the white (#f8f5f0) ground over a paper (#e9e2d8) sidebar with rust accents,
 * dark mode the ink (#141011) ground with amber accents and no garnet reds. Radius is 0 and
 * shadows are off everywhere.
 *
 * The values match the brand pack the on-prem deployment injected into a stock LibreChat
 * (`clients/nobodywho/brand/theme.css`), so a deployment moving to `interface.theme: nobodywho`
 * keeps its look. Hover and active fills are opaque: LibreChat stacks them (a selected sidebar
 * row and its title area), so the design's ink tints are held as their composite on paper.
 *
 * Status, series, file-type, avatar and illustration colors are not part of the brand and
 * resolve to LibreChat's defaults for the mode.
 */

type Palette = {
  ground: string;
  paper: string;
  paperAlt: string;
  hover: string;
  active: string;
  ink: string;
  inkMuted: string;
  inkSubtle: string;
  border: string;
  borderMedium: string;
  borderStrong: string;
  accent: string;
  accentHover: string;
  action: string;
  actionHover: string;
  onAction: string;
  link: string;
  linkHover: string;
  destructive: string;
  destructiveHover: string;
  syntax: {
    keyword: string;
    builtin: string;
    string: string;
    number: string;
    title: string;
    comment: string;
  };
};

const lightPalette: Palette = {
  ground: '248 245 240', // #f8f5f0 (t-white)
  paper: '233 226 216', // #e9e2d8 (t-paper)
  paperAlt: '233 226 216', // #e9e2d8 (t-paper)
  hover: '221 214 204', // ink at 6% on paper
  active: '213 205 197', // ink at 10% on paper
  ink: '28 20 22', // #1c1416 (t-ink-soft)
  inkMuted: '88 82 81', // #585251, ink at 70% darkened to clear 4.5:1 on the active fill
  inkSubtle: '112 106 105', // #706a69, ink at 60%
  border: '204 200 196', // #ccc8c4
  borderMedium: '182 178 175', // #b6b2af
  borderStrong: '164 160 157', // #a4a09d
  accent: '201 80 31', // #c9501f (rust)
  accentHover: '184 67 26', // #b8431a (rust-deep)
  action: '184 67 26', // #b8431a (rust-deep), keeps a label on it readable
  actionHover: '161 57 22', // #a13916, one step past rust-deep
  onAction: '248 245 240', // #f8f5f0 (t-white)
  link: '161 57 22', // #a13916, rust-deep darkened to clear 4.5:1 on paper
  linkHover: '140 48 18', // #8c3012
  destructive: '185 28 28', // #b91c1c, LibreChat's
  destructiveHover: '153 27 27', // #991b1b, LibreChat's
  syntax: {
    keyword: '184 67 26', // #b8431a
    builtin: '180 70 24', // #b44618
    string: '114 40 26', // #72281a
    number: '78 20 17', // #4e1411
    title: '28 20 22', // #1c1416
    comment: '112 106 105', // #706a69
  },
};

const darkPalette: Palette = {
  ground: '20 16 17', // #141011 (t-ink)
  paper: '28 20 22', // #1c1416 (t-ink-soft)
  paperAlt: '34 24 26', // #22181a
  hover: '45 37 39', // cream at 8% on ink-soft
  active: '58 50 51', // cream at 14% on ink-soft
  ink: '244 237 230', // #f4ede6 (cream)
  inkMuted: '168 162 158', // #a8a29e
  inkSubtle: '132 126 124', // #847e7c
  border: '56 51 51', // #383333
  borderMedium: '92 87 85', // #5c5755
  borderStrong: '132 126 124', // #847e7c
  accent: '242 160 46', // #f2a02e (amber)
  accentHover: '236 154 44', // #ec9a2c
  action: '242 160 46', // #f2a02e (amber)
  actionHover: '236 154 44', // #ec9a2c
  onAction: '20 16 17', // #141011 (t-ink)
  link: '242 160 46', // #f2a02e (amber)
  linkHover: '236 154 44', // #ec9a2c
  destructive: '239 110 90', // #ef6e5a, a coral the ink label reads on, not a garnet
  destructiveHover: '226 92 74', // #e25c4a
  syntax: {
    keyword: '242 160 46', // #f2a02e
    builtin: '226 116 38', // #e27426
    string: '226 116 38', // #e27426
    number: '236 154 44', // #ec9a2c
    title: '244 237 230', // #f4ede6
    comment: '132 126 124', // #847e7c
  },
};

const nobodyWhoColors = (p: Palette): IThemeRGB => ({
  'rgb-text-primary': p.ink,
  'rgb-text-secondary': p.inkMuted,
  'rgb-text-secondary-alt': p.inkMuted,
  'rgb-text-tertiary': p.inkMuted,
  'rgb-text-muted': p.inkMuted,
  'rgb-badge-label': p.ink,
  'rgb-shimmer-base': p.ink,
  'rgb-shimmer-dip': p.inkSubtle,

  'rgb-link': p.link,
  'rgb-link-hover': p.linkHover,
  'rgb-link-visited': p.link,
  'rgb-link-prose': p.link,
  'rgb-link-inline': p.link,
  'rgb-accent-primary': p.accent,
  'rgb-accent-primary-hover': p.accentHover,

  'rgb-ring-primary': p.accent,
  'rgb-focus-outline': p.accent,
  'rgb-focus-control': p.accent,
  'rgb-focus-subtle': p.accent,

  'rgb-header-primary': p.ground,
  'rgb-header-hover': p.hover,
  'rgb-header-button-hover': p.hover,

  'rgb-presentation': p.ground,
  'rgb-page-canvas': p.ground,
  'rgb-surface-canvas': p.ground,
  'rgb-surface-sidebar': p.paper,
  'rgb-drawer-edge': p.paper,
  'rgb-surface-primary': p.ground,
  'rgb-surface-primary-alt': p.paper,
  'rgb-surface-primary-contrast': p.paper,
  'rgb-surface-secondary': p.paper,
  'rgb-surface-secondary-alt': p.paperAlt,
  'rgb-surface-tertiary': p.paperAlt,
  'rgb-surface-tertiary-alt': p.ground,
  'rgb-surface-dialog': p.ground,
  'rgb-dialog-title': p.ink,
  'rgb-surface-chat': p.ground,
  'rgb-surface-composer': p.ground,
  'rgb-surface-search': p.ground,
  'rgb-surface-card': p.ground,
  'rgb-surface-card-hover': p.hover,
  'rgb-surface-menu': p.ground,
  'rgb-surface-popover': p.ground,
  'rgb-surface-tooltip': p.ink,
  'rgb-text-tooltip': p.ground,
  'rgb-surface-user-message': p.paper,
  'rgb-chart-widget-surface': p.ground,
  'rgb-chart-widget-stroke': p.border,

  'rgb-surface-hover': p.hover,
  'rgb-surface-hover-alt': p.hover,
  'rgb-surface-pressed': p.active,
  'rgb-surface-composer-hover': p.hover,
  'rgb-surface-active': p.active,
  'rgb-surface-active-alt': p.hover,
  'rgb-surface-nav-hover': p.hover,
  'rgb-surface-nav-selected': p.active,
  'rgb-surface-tab-selected': p.active,

  'rgb-surface-submit': p.action,
  'rgb-surface-submit-hover': p.actionHover,
  'rgb-button-primary': p.action,
  'rgb-button-primary-hover': p.actionHover,
  'rgb-surface-destructive': p.destructive,
  'rgb-surface-destructive-hover': p.destructiveHover,
  'rgb-surface-inverted': p.ink,
  'rgb-surface-inverted-hover': p.inkMuted,
  'rgb-surface-inverted-pressed': p.inkMuted,
  'rgb-text-inverted': p.ground,
  'rgb-text-on-status': p.onAction,

  'rgb-surface-code': p.ground,
  'rgb-surface-code-body': p.ground,
  'rgb-surface-code-inline': p.paperAlt,
  'rgb-prose-bullet': p.borderMedium,
  'rgb-prose-quote-bar': p.borderMedium,

  'rgb-border-light': p.border,
  'rgb-border-medium': p.borderMedium,
  'rgb-border-medium-alt': p.borderMedium,
  'rgb-border-heavy': p.borderStrong,
  'rgb-border-xheavy': p.borderStrong,
  'rgb-border-menu': p.border,
  'rgb-border-control': p.borderMedium,
  'rgb-border-field-focus': p.ink,
  'rgb-field-fill': p.ground,
  'rgb-field-text': p.ink,
  'rgb-select-fill': p.ground,
  'rgb-select-edge': p.borderMedium,
  'rgb-button-neutral-border': p.borderMedium,
  'rgb-button-neutral-text': p.ink,
  'rgb-button-neutral-hover': p.hover,
  'rgb-checkbox-fill': p.ground,
  'rgb-switch-thumb': p.ground,
  'rgb-switch-unchecked': p.borderStrong,
  'rgb-table-header-text': p.inkMuted,
  'rgb-table-header-fill': p.paper,

  'rgb-surface-disabled': p.paperAlt,
  'rgb-text-disabled': p.inkSubtle,
  'rgb-border-disabled': p.border,

  'rgb-avatar-placeholder': p.paper,
  'rgb-brand-purple': p.action,

  'rgb-syntax-text': p.ink,
  'rgb-syntax-comment': p.syntax.comment,
  'rgb-syntax-meta': p.inkMuted,
  'rgb-syntax-builtin': p.syntax.builtin,
  'rgb-syntax-keyword': p.syntax.keyword,
  'rgb-syntax-string': p.syntax.string,
  'rgb-syntax-attr': p.syntax.number,
  'rgb-syntax-title': p.syntax.title,
});

export const nobodyWhoLightTheme: IThemeRGB = nobodyWhoColors(lightPalette);
export const nobodyWhoDarkTheme: IThemeRGB = nobodyWhoColors(darkPalette);

const sans = "'Inter Tight', 'Helvetica Neue', Helvetica, Arial, sans-serif";
const mono = "'IBM Plex Mono', ui-monospace, SFMono-Regular, Menlo, monospace";

/** "Radius is 0 everywhere." "Shadows: none, inner or outer." */
const nobodyWhoAppearance: Partial<IThemeAppearance> = {
  controlRadius: '0px',
  roundControlRadius: '0px',
  surfaceRadius: '0px',
  largeSurfaceRadius: '0px',
  menuRadius: '0px',
  popoverRadius: '0px',
  menuPanelRadius: '0px',
  compactPanelRadius: '0px',
  composerActionRadius: '0px',
  tooltipRadius: '0px',
  tabRadius: '0px',
  checkboxRadius: '0px',
  authControlRadius: '0px',
  authActionRadius: '0px',
  radiusSm: '0px',
  radiusMd: '0px',
  radiusLg: '0px',
  radiusXl: '0px',
  radius2xl: '0px',
  radius3xl: '0px',
  fontFamily: sans,
  displayFontFamily: sans,
  dialogTitleFontFamily: sans,
  monoFontFamily: mono,
  shadow2xs: 'none',
  shadowXs: 'none',
  shadowSm: 'none',
  shadowMd: 'none',
  shadowLg: 'none',
  shadowXl: 'none',
  shadow2xl: 'none',
  elevationSurface: 'none',
  elevationDrag: 'none',
  menuShadow: 'none',
  tooltipShadow: 'none',
};

export const nobodyWhoTheme: ThemeDefinition = Object.freeze({
  version: 1,
  name: 'nobodywho',
  modes: {
    light: { colors: nobodyWhoLightTheme, appearance: nobodyWhoAppearance },
    dark: { colors: nobodyWhoDarkTheme, appearance: nobodyWhoAppearance },
  },
});
