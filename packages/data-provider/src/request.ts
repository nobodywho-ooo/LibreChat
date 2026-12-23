/* eslint-disable @typescript-eslint/no-explicit-any */
import axios from 'axios';
import type { AxiosRequestConfig, AxiosResponse } from 'axios';
import * as endpoints from './api-endpoints';

async function _get<T>(url: string, options?: AxiosRequestConfig): Promise<T> {
  const response = await axios.get(url, { ...options });
  return response.data;
}

async function _getResponse<T = unknown>(
  url: string,
  options?: AxiosRequestConfig,
): Promise<AxiosResponse<T>> {
  return await axios.get<T>(url, { ...options });
}

async function _post(url: string, data?: any, options?: AxiosRequestConfig) {
  const response = await axios.post(url, JSON.stringify(data), {
    ...options,
    headers: { 'Content-Type': 'application/json' },
  });
  return response.data;
}

async function _postMultiPart(url: string, formData: FormData, options?: AxiosRequestConfig) {
  const response = await axios.post(url, formData, {
    ...options,
    headers: { 'Content-Type': 'multipart/form-data' },
  });
  return response.data;
}

async function _postTTS(url: string, formData: FormData, options?: AxiosRequestConfig) {
  const response = await axios.post(url, formData, {
    ...options,
    headers: { 'Content-Type': 'multipart/form-data' },
    responseType: 'arraybuffer',
  });
  return response.data;
}

async function _put(url: string, data?: any) {
  const response = await axios.put(url, JSON.stringify(data), {
    headers: { 'Content-Type': 'application/json' },
  });
  return response.data;
}

async function _putBody(url: string, body: Blob, options?: AxiosRequestConfig) {
  const response = await axios.put(url, body, {
    ...options,
    headers: { 'Content-Type': 'application/octet-stream' },
  });
  return response.data;
}

async function _delete<T>(url: string): Promise<T> {
  const response = await axios.delete(url);
  return response.data;
}

async function _deleteWithOptions<T>(url: string, options?: AxiosRequestConfig): Promise<T> {
  const response = await axios.delete(url, { ...options });
  return response.data;
}

async function _patch(url: string, data?: any) {
  const response = await axios.patch(url, JSON.stringify(data), {
    headers: { 'Content-Type': 'application/json' },
  });
  return response.data;
}

const AUTH_REDIRECT_EVENT = 'authRedirectStarted';
const AUTH_REDIRECT_STORAGE_KEY = 'librechat.auth.redirect.startedAt';
const AUTH_REDIRECT_DEDUPE_MS = 15_000;

const SHARE_PAGE_PATH_REGEX = /^\/share\/[^/]+\/?$/;
const SHARED_MESSAGES_PATH_REGEX = /^\/api\/share\/[^/]+$/;
const SHARE_FORK_PATH_REGEX = /^\/api\/share\/[^/]+\/fork$/;
const SESSION_PROBE_PATH_REGEX = /^\/api\/(user|identity\/.*)$/;

const normalizePathname = (pathname: string) =>
  pathname.startsWith('/') ? pathname : `/${pathname}`;

const stripBasePath = (pathname: string) => {
  const normalizedPathname = normalizePathname(pathname);
  const baseUrl = endpoints.apiBaseUrl();
  if (!baseUrl) {
    return normalizedPathname;
  }

  const normalizedBaseUrl = normalizePathname(baseUrl);
  if (
    normalizedPathname === normalizedBaseUrl ||
    normalizedPathname.startsWith(`${normalizedBaseUrl}/`)
  ) {
    return normalizedPathname.slice(normalizedBaseUrl.length) || '/';
  }
  return normalizedPathname;
};

const isSharePage = () => SHARE_PAGE_PATH_REGEX.test(stripBasePath(window.location.pathname));

const getRequestPathname = (url?: string) => {
  if (typeof url !== 'string') {
    return '';
  }
  try {
    return new URL(url, window.location.origin).pathname;
  } catch {
    return url.split(/[?#]/)[0] ?? '';
  }
};

/** On a share page only the shared data and the "continue this chat" fork send a logged-out
 *  viewer to login; other queries on that page fail quietly. */
const isShareLoginRequest = (url?: string, method?: string) => {
  const path = stripBasePath(getRequestPathname(url));
  return (
    (method?.toLowerCase() === 'get' && SHARED_MESSAGES_PATH_REGEX.test(path)) ||
    (method?.toLowerCase() === 'post' && SHARE_FORK_PATH_REGEX.test(path))
  );
};

/** The auth context reads `/api/user` and the identity flows to learn whether a session exists,
 *  so their 401s are answers, not a reason to leave the page. */
const isSessionProbe = (url?: string) =>
  SESSION_PROBE_PATH_REGEX.test(stripBasePath(getRequestPathname(url)));

const shouldRedirectToLogin = (url?: string, method?: string) =>
  !isSessionProbe(url) && (!isSharePage() || isShareLoginRequest(url, method));

const lastRedirectStartedAt = (): number => {
  try {
    const startedAt = Number(window.localStorage.getItem(AUTH_REDIRECT_STORAGE_KEY));
    return Number.isFinite(startedAt) ? startedAt : 0;
  } catch {
    return 0;
  }
};

const redirectToLoginOnce = () => {
  if (Date.now() - lastRedirectStartedAt() < AUTH_REDIRECT_DEDUPE_MS) {
    return;
  }
  try {
    window.localStorage.setItem(AUTH_REDIRECT_STORAGE_KEY, String(Date.now()));
  } catch {
    // localStorage can be blocked in embedded/private contexts.
  }

  const href = endpoints.apiBaseUrl() + endpoints.buildLoginRedirectUrl();
  window.dispatchEvent(
    new CustomEvent(AUTH_REDIRECT_EVENT, { detail: { href, inDocument: false } }),
  );
  window.location.href = href;
};

async function _authenticatedFetch(url: string, options?: RequestInit): Promise<Response> {
  const response = await fetch(url, options);
  if (
    typeof window !== 'undefined' &&
    response.status === 401 &&
    shouldRedirectToLogin(url, options?.method ?? 'get')
  ) {
    redirectToLoginOnce();
  }
  return response;
}

if (typeof window !== 'undefined') {
  axios.interceptors.response.use(
    (response) => response,
    (error) => {
      const config = error.config as AxiosRequestConfig | undefined;
      if (error.response?.status === 401 && shouldRedirectToLogin(config?.url, config?.method)) {
        redirectToLoginOnce();
      }
      return Promise.reject(error);
    },
  );
}

export default {
  get: _get,
  getResponse: _getResponse,
  post: _post,
  postMultiPart: _postMultiPart,
  postTTS: _postTTS,
  put: _put,
  putBody: _putBody,
  delete: _delete,
  deleteWithOptions: _deleteWithOptions,
  patch: _patch,
  authenticatedFetch: _authenticatedFetch,
};
