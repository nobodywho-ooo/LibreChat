/**
 * @jest-environment @happy-dom/jest-environment
 */
import axios from 'axios';
import type { InternalAxiosRequestConfig } from 'axios';

/** happy-dom lets tests replace window.location, which jsdom 26+ blocks. */

const mockAdapter = jest.fn();
let originalAdapter: typeof axios.defaults.adapter;
let savedLocation: Location;
let dataRequest: typeof import('../src/request').default;

function reject401(config: InternalAxiosRequestConfig) {
  return Promise.reject({ response: { status: 401 }, config });
}

function trackLocation(pathname: string): string[] {
  let href = `http://localhost${pathname}`;
  const writes: string[] = [];
  Object.defineProperty(window, 'location', {
    value: {
      ...window.location,
      origin: 'http://localhost',
      pathname,
      search: '',
      hash: '',
      get href() {
        return href;
      },
      set href(value: string) {
        writes.push(value);
        href = value;
      },
    },
    writable: true,
    configurable: true,
  });
  return writes;
}

beforeAll(async () => {
  originalAdapter = axios.defaults.adapter;
  axios.defaults.adapter = mockAdapter;
  dataRequest = (await import('../src/request')).default;
});

beforeEach(() => {
  mockAdapter.mockReset();
  mockAdapter.mockImplementation(reject401);
  savedLocation = window.location;
});

afterEach(() => {
  window.localStorage.clear();
  Object.defineProperty(window, 'location', {
    value: savedLocation,
    writable: true,
    configurable: true,
  });
});

afterAll(() => {
  axios.defaults.adapter = originalAdapter;
});

describe('401 handling', () => {
  it('sends the user to login and keeps the page they were on', async () => {
    const writes = trackLocation('/c/abc');

    await expect(dataRequest.get('/api/convos')).rejects.toBeDefined();

    expect(writes).toEqual(['/login?redirect_to=%2Fc%2Fabc']);
  });

  it('redirects once for a burst of 401s', async () => {
    const writes = trackLocation('/c/abc');

    await Promise.allSettled([
      dataRequest.get('/api/convos'),
      dataRequest.get('/api/models'),
      dataRequest.get('/api/endpoints'),
    ]);

    expect(writes).toHaveLength(1);
  });

  it.each(['/api/user', '/api/identity/self-service/login/browser'])(
    'treats a 401 from the session probe %s as an answer, not a redirect',
    async (url) => {
      const writes = trackLocation('/c/abc');

      await expect(dataRequest.get(url)).rejects.toBeDefined();

      expect(writes).toEqual([]);
    },
  );

  it('ignores unrelated 401s on a public share page', async () => {
    const writes = trackLocation('/share/xyz');

    await expect(dataRequest.get('/api/convos')).rejects.toBeDefined();

    expect(writes).toEqual([]);
  });

  it('sends a share-page viewer to login when the shared conversation needs a session', async () => {
    const writes = trackLocation('/share/xyz');

    await expect(dataRequest.get('/api/share/xyz')).rejects.toBeDefined();

    expect(writes).toEqual(['/login?redirect_to=%2Fshare%2Fxyz']);
  });

  it('redirects on a 401 from an authenticated fetch', async () => {
    const writes = trackLocation('/c/abc');
    const fetchSpy = jest.spyOn(global, 'fetch').mockResolvedValue({ status: 401 } as Response);

    await dataRequest.authenticatedFetch('/api/files/speech/tts', { method: 'POST' });
    fetchSpy.mockRestore();

    expect(writes).toEqual(['/login?redirect_to=%2Fc%2Fabc']);
  });
});
