import { resolveTheme, validateThemeDefinition } from 'librechat-data-provider';
import type { ThemeMode, IThemeRGB } from 'librechat-data-provider';
import { nobodyWhoTheme } from './nobodywho';

type Rgb = [number, number, number];

const toRgb = (theme: IThemeRGB, token: keyof IThemeRGB): Rgb => {
  const parts = theme[token]?.trim().split(/\s+/).map(Number);
  if (parts?.length !== 3 || parts.some(Number.isNaN)) {
    throw new Error(`theme token "${token}" is not an "R G B" triplet`);
  }
  return [parts[0], parts[1], parts[2]];
};

const channel = (value: number): number => {
  const c = value / 255;
  return c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
};

const luminance = ([r, g, b]: Rgb): number =>
  0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);

const contrast = (a: Rgb, b: Rgb): number => {
  const [lighter, darker] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (lighter + 0.05) / (darker + 0.05);
};

const below = (
  theme: IThemeRGB,
  minimum: number,
  foregrounds: Array<keyof IThemeRGB>,
  backgrounds: Array<keyof IThemeRGB>,
): string[] =>
  foregrounds.flatMap((foreground) =>
    backgrounds.flatMap((background) => {
      const ratio = contrast(toRgb(theme, foreground), toRgb(theme, background));
      return ratio < minimum ? [`${foreground} on ${background}: ${ratio.toFixed(2)}:1`] : [];
    }),
  );

const canvases: Array<keyof IThemeRGB> = [
  'rgb-surface-canvas',
  'rgb-surface-sidebar',
  'rgb-surface-primary',
  'rgb-surface-secondary',
  'rgb-surface-tertiary',
  'rgb-surface-dialog',
  'rgb-surface-user-message',
  'rgb-surface-hover',
  'rgb-surface-active',
];

const modes: ThemeMode[] = ['light', 'dark'];

describe('nobodywho theme definition', () => {
  it('validates as a data-only theme definition', () => {
    expect(validateThemeDefinition(nobodyWhoTheme)).toEqual([]);
  });

  it('squares every corner and drops every shadow', () => {
    const appearance = nobodyWhoTheme.modes.light?.appearance ?? {};
    const radii = Object.entries(appearance).filter(([key]) => /Radius$|^radius/.test(key));
    const shadows = Object.entries(appearance).filter(([key]) => /[sS]hadow|^elevation/.test(key));
    expect(radii.length).toBeGreaterThan(0);
    expect(radii.filter(([, value]) => value !== '0px')).toEqual([]);
    expect(shadows.filter(([, value]) => value !== 'none')).toEqual([]);
  });
});

describe.each(modes)('nobodywho %s palette', (mode) => {
  const theme = resolveTheme(nobodyWhoTheme, mode).colors;

  it('keeps body and secondary text at WCAG AA on every canvas', () => {
    expect(
      below(theme, 4.5, ['rgb-text-primary', 'rgb-text-secondary', 'rgb-text-tertiary'], canvases),
    ).toEqual([]);
  });

  it('keeps links at WCAG AA on the page and the sidebar', () => {
    expect(below(theme, 4.5, ['rgb-link'], ['rgb-surface-canvas', 'rgb-surface-sidebar'])).toEqual(
      [],
    );
  });

  it('keeps button labels at WCAG AA on their fills', () => {
    expect([
      ...below(
        theme,
        4.5,
        ['rgb-text-on-status'],
        [
          'rgb-surface-submit',
          'rgb-surface-submit-hover',
          'rgb-surface-destructive',
          'rgb-surface-destructive-hover',
        ],
      ),
      ...below(
        theme,
        4.5,
        ['rgb-text-inverted'],
        ['rgb-surface-inverted', 'rgb-button-primary', 'rgb-button-primary-hover'],
      ),
    ]).toEqual([]);
  });

  it('keeps every syntax colour at WCAG AA on the code surface', () => {
    expect(
      below(
        theme,
        4.5,
        [
          'rgb-syntax-text',
          'rgb-syntax-comment',
          'rgb-syntax-keyword',
          'rgb-syntax-string',
          'rgb-syntax-builtin',
          'rgb-syntax-attr',
          'rgb-syntax-title',
        ],
        ['rgb-surface-code', 'rgb-surface-code-body'],
      ),
    ).toEqual([]);
  });
});
