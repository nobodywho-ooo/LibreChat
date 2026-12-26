import type { TranslationResource } from './i18n';
import {
  __resetLocaleForTests,
  __setLocaleLoaderForTests,
  changeLanguageSafely,
  ensureLocale,
  initializeI18n,
  normalizeLocale,
} from './i18n';
import English from './en/translation.json';
import Danish from './da/translation.json';
import { TranslationKeys } from '~/hooks';
import i18n from './i18n';

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((promiseResolve, promiseReject) => {
    resolve = promiseResolve;
    reject = promiseReject;
  });

  return { promise, resolve, reject };
}

describe('i18next translation tests', () => {
  // Ensure i18next is initialized before any tests run
  beforeAll(async () => {
    await initializeI18n();
  });

  afterEach(async () => {
    await changeLanguageSafely('en');
  });

  it('should return the correct translation for a valid key in English', async () => {
    await changeLanguageSafely('en');
    expect(i18n.t('com_ui_examples')).toBe(English.com_ui_examples);
  });

  it('should return the correct translation for a valid key in Danish', async () => {
    await changeLanguageSafely('da');
    expect(i18n.t('com_ui_examples')).toBe(Danish.com_ui_examples);
  });

  it('should fallback to English for an invalid language code', async () => {
    // When an invalid language is provided, i18next should fallback to English
    await changeLanguageSafely('invalid-code');
    expect(i18n.t('com_ui_examples')).toBe(English.com_ui_examples);
  });

  it('should return the key itself for an invalid key', async () => {
    await changeLanguageSafely('en');
    expect(i18n.t('invalid-key' as TranslationKeys)).toBe('invalid-key'); // Returns the key itself
  });

  it('should correctly format placeholders in the translation', async () => {
    await changeLanguageSafely('en');
    expect(i18n.t('com_endpoint_default_with_num', { 0: 'John' })).toBe('default: John');

    await changeLanguageSafely('da');
    expect(i18n.t('com_endpoint_default_with_num', { 0: 'Marie' })).toBe('standard: Marie');
  });

  it('should normalize language selector values to locale files', () => {
    expect(normalizeLocale('en-US')).toBe('en');
    expect(normalizeLocale('en-GB')).toBe('en');
    expect(normalizeLocale('da-DK')).toBe('da');
    expect(normalizeLocale('da')).toBe('da');
  });

  it('should fall back to English for a language this build does not ship', () => {
    expect(normalizeLocale('de-DE')).toBe('en');
    expect(normalizeLocale('zh-Hant')).toBe('en');
  });

  it('should reuse an in-flight locale load', async () => {
    __resetLocaleForTests('da');
    const pendingLocale = deferred<{ default: TranslationResource }>();
    const loadLocale = jest.fn(() => pendingLocale.promise);
    const restoreLoader = __setLocaleLoaderForTests('da', loadLocale);

    const firstLoad = ensureLocale('da-DK');
    const secondLoad = ensureLocale('da-DK');

    expect(loadLocale).toHaveBeenCalledTimes(1);

    pendingLocale.resolve({ default: { com_ui_examples: 'danske eksempler' } });

    await expect(Promise.all([firstLoad, secondLoad])).resolves.toEqual(['da', 'da']);
    expect(i18n.getResource('da', 'translation', 'com_ui_examples')).toBe('danske eksempler');

    restoreLoader();
    __resetLocaleForTests('da');
  });

  it('should retry a locale load after a transient failure', async () => {
    __resetLocaleForTests('da');
    const consoleErrorSpy = jest.spyOn(console, 'error').mockImplementation(() => undefined);
    let callCount = 0;
    const restoreLoader = __setLocaleLoaderForTests('da', async () => {
      callCount += 1;
      if (callCount === 1) {
        throw new Error('temporary chunk failure');
      }

      return { default: { com_ui_examples: 'danske eksempler' } };
    });

    await expect(ensureLocale('da-DK')).resolves.toBe('en');
    await expect(ensureLocale('da-DK')).resolves.toBe('da');

    expect(callCount).toBe(2);
    expect(i18n.getResource('da', 'translation', 'com_ui_examples')).toBe('danske eksempler');

    restoreLoader();
    __resetLocaleForTests('da');
    consoleErrorSpy.mockRestore();
  });

  it('should only apply the newest rapid language switch', async () => {
    __resetLocaleForTests('da');
    const daLocale = deferred<{ default: TranslationResource }>();
    const restoreDa = __setLocaleLoaderForTests('da', () => daLocale.promise);

    const firstSwitch = changeLanguageSafely('da-DK');
    const latestSwitch = changeLanguageSafely('en-US');

    await expect(latestSwitch).resolves.toBe('en');
    daLocale.resolve({ default: { com_ui_examples: 'danske eksempler' } });
    await firstSwitch;
    expect(i18n.language).toBe('en');
    expect(document.documentElement.lang).toBe('en');

    restoreDa();
    __resetLocaleForTests('da');
  });

  it('should apply a slower load when it is the newest request', async () => {
    __resetLocaleForTests('da');
    const daLocale = deferred<{ default: TranslationResource }>();
    const restoreDa = __setLocaleLoaderForTests('da', () => daLocale.promise);

    const firstSwitch = changeLanguageSafely('en-US');
    const latestSwitch = changeLanguageSafely('da-DK');
    await firstSwitch;

    daLocale.resolve({ default: { com_ui_examples: 'danske eksempler' } });
    await expect(latestSwitch).resolves.toBe('da');
    expect(i18n.language).toBe('da');
    expect(document.documentElement.lang).toBe('da');

    restoreDa();
    __resetLocaleForTests('da');
  });
});

describe('English plural key families', () => {
  const keys = new Set(Object.keys(English));
  const pluralSuffix = /_(zero|one|two|few|many|other)$/;
  const bases = [...keys].flatMap((key) => {
    const match = key.match(pluralSuffix);
    return match ? [key.slice(0, -match[0].length)] : [];
  });

  it.each([...new Set(bases)])('%s has _one and _other forms and no bare base key', (base) => {
    expect(keys.has(`${base}_one`)).toBe(true);
    expect(keys.has(`${base}_other`)).toBe(true);
    expect(keys.has(base)).toBe(false);
  });

  it('resolves the form from the base key and count', async () => {
    await initializeI18n();
    await changeLanguageSafely('en');
    expect(i18n.t('com_ui_tools_count', { count: 1 })).toBe('1 tool');
    expect(i18n.t('com_ui_tools_count', { count: 2 })).toBe('2 tools');
    expect(i18n.t('com_ui_duration_announced_seconds', { count: 1, value: '1' })).toBe(
      'took 1 second',
    );
    expect(i18n.t('com_ui_duration_announced_seconds', { count: 1.4, value: '1.4' })).toBe(
      'took 1.4 seconds',
    );
  });
});
