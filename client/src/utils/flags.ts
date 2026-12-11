/** Web search is a deployment choice made at build time: air-gapped installs leave
 *  `VITE_WEB_SEARCH_ENABLED` unset, and the server needs `SERPER_API_KEY` for searches to run. */
export function isWebSearchDeployed(): boolean {
  return import.meta.env?.VITE_WEB_SEARCH_ENABLED === 'true';
}
