// The public homepage and personal Neo Gateway use separate hosts.
// Neo.app owns all personal authentication and OAuth; the edge routes transport only.
const webAssets = new Set([
  '/', '/index.html', '/style.css', '/neo-local.svg', '/neo-system.svg',
  '/neo-work.svg', '/neo-work-mobile.svg', '/neo-mission.svg', '/neo-mission-mobile.svg',
  '/robots.txt', '/sitemap.xml', '/favicon.ico',
  '/files/z-chat/bootstrap.md', '/files/deepseek/bootstrap.md', '/setup', '/setup/',
  '/setup/index.html', '/setup/setup.css', '/setup/setup.js'
]);
export function isWebsiteAsset(pathname) {
  return webAssets.has(pathname);
}
export function upstreamURL(input, origin) {
  const external = new URL(input);
  const upstream = new URL(origin);
  if (upstream.protocol !== 'https:' || upstream.username || upstream.password ||
      upstream.search || upstream.hash || upstream.pathname !== '/' || upstream.port)
    throw new Error('Invalid Neo tunnel origin.');
  upstream.pathname = external.pathname;
  upstream.search = external.search;
  return upstream;
}
export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (!(['neo.qili2.com', 'my.neo.qili2.com'].includes(url.hostname)) || url.protocol !== 'https:') {
      return new Response('Not found', { status: 404 });
    }
    if (url.hostname === 'neo.qili2.com') {
      return isWebsiteAsset(url.pathname)
        ? env.ASSETS.fetch(request)
        : new Response('Not found', {status: 404, headers: {'Cache-Control': 'no-store'}});
    }
    if (!env.NEO_TUNNEL_ORIGIN) {
      return new Response('Neo MCP origin is not configured', {status: 503});
    }
    const target = upstreamURL(url.href, env.NEO_TUNNEL_ORIGIN);
    const proxied = new Request(target.href, request);
    // OAuth redirects go back to the browser, not a subrequest.
    const outgoing = new Request(proxied, {redirect: 'manual'});
    let response;
    try {
      response = await fetch(outgoing);
    } catch {
      return new Response('Neo MCP origin unavailable', {status: 502, headers: {'Cache-Control':'no-store'}});
    }
    if (response.status === 101) return response;
    const headers = new Headers(response.headers);
    headers.set('Cache-Control', 'no-store');
    return new Response(response.body, {
      status: response.status,
      statusText: response.statusText,
      headers
    });
  }
};
