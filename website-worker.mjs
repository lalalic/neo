// Only the public Neo homepage and explicitly published assets belong here.
// The personal my.neo.qili2.com host routes DIRECTLY to Neo.app through the
// existing named Cloudflare Tunnel; this Worker must never proxy OAuth or MCP.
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
export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.protocol !== 'https:' || url.hostname !== 'neo.qili2.com')
      return new Response('Not found', {status: 404, headers: {'Cache-Control': 'no-store'}});
    return isWebsiteAsset(url.pathname)
      ? env.ASSETS.fetch(request)
      : new Response('Not found', {status: 404, headers: {'Cache-Control': 'no-store'}});
  }
};
