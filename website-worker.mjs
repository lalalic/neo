// Only the public Neo homepage and explicitly published assets belong here.
// The separate personal hostname routes DIRECTLY to Neo.app through the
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
const latestReleaseAPI = 'https://api.github.com/repos/lalalic/neox/releases/latest';
const publicReleases = 'https://github.com/lalalic/neox/releases';

// GitHub uses versioned asset names. Resolve the *published* release rather
// than guessing from a source commit or following an untrusted asset URL.
export function latestMacDownloadURL(release) {
  if (!release || release.draft || release.prerelease ||
      !/^neo-v(\d+\.\d+\.\d+)$/.test(release.tag_name)) return null;
  const version = release.tag_name.slice('neo-v'.length);
  const file = `Neo-${version}-macos.dmg`;
  const expected = `${publicReleases}/download/${release.tag_name}/${file}`;
  return release.assets?.some(asset =>
    asset.name === file && asset.state === 'uploaded' &&
    asset.browser_download_url === expected
  ) ? expected : null;
}

export function createWebsiteWorker(fetchRelease = fetch) {
  return {
    async fetch(request, env) {
      const url = new URL(request.url);
      if (url.protocol !== 'https:' || url.hostname !== 'neo.qili2.com')
        return new Response('Not found', {status: 404, headers: {'Cache-Control': 'no-store'}});

      if (url.pathname === '/download/mac') {
        if (request.method !== 'GET' && request.method !== 'HEAD')
          return new Response('Method not allowed', {status: 405, headers: {Allow: 'GET, HEAD'}});
        try {
          const releaseResponse = await fetchRelease(latestReleaseAPI, {
            headers: {'Accept': 'application/vnd.github+json', 'User-Agent': 'Neo-Homepage'},
            cf: {cacheEverything: true, cacheTtlByStatus: {'200-299': 300, '400-599': 0}}
          });
          if (!releaseResponse.ok) throw new Error('GitHub release lookup failed');
          const download = latestMacDownloadURL(await releaseResponse.json());
          if (!download) throw new Error('No published macOS DMG found');
          return new Response(null, {
            status: 302,
            headers: {'Location': download, 'Cache-Control': 'public, max-age=60'}
          });
        } catch {
          // Never redirect to a draft, prerelease, arbitrary URL or older
          // hard-coded build when GitHub is unavailable.
          return new Response(`Latest download temporarily unavailable. Browse ${publicReleases}`, {
            status: 503,
            headers: {'Cache-Control': 'no-store', 'Content-Type': 'text/plain; charset=utf-8'}
          });
        }
      }
      return isWebsiteAsset(url.pathname)
        ? env.ASSETS.fetch(request)
        : new Response('Not found', {status: 404, headers: {'Cache-Control': 'no-store'}});
    }
  };
}

export default createWebsiteWorker();
