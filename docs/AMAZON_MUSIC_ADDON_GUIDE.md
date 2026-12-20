# Amazon Music Add-on for ReChord - Build & Deploy on Vercel

> **Verified 2026-12-21 against a live account** (music.amazon.com, Chrome DevTools):
> - API: `POST https://gql.music.amazon.com/` - Apollo GraphQL with **persisted queries**
>   (`operationName` + `sha256Hash` per operation).
> - **Search works:** `SpecSearchPage` (hash `6e824732…`) - variables `searchText`,
>   `specifications: [{label, types, limit}]`, `isAuthenticated`, `audiobooksEnabled`,
>   `merchEnabled`, `categoryInEntityUnionEnabled`. Returns Track/Album/Artist/Playlist
>   entities with ASINs, titles, artwork and durations.
> - **Lookup works:** "In the Night" by Fly By Midnight resolves to track ASIN
>   `B0B9P4WB9L`.
> - **Playback is DRM-limited on the web:** `Transport` (hash `e495006b…`) returns track
>   metadata plus only a **30-second preview MP3** (`previewUrl` - a signed CloudFront
>   URL). The real player uses `CreateRemoteQueue`/`FetchRemoteQueue` with
>   `format: ENCRYPTED_OPUS_FLAC`, `drmType: WIDEVINE`; a plain-FLAC queue creates and
>   lists entries fine but the response carries no stream URL - the audio is handed to
>   the browser through Widevine, which a plain Vercel function cannot decrypt.
>
> So a Tidal-style add-on for Amazon Music can deliver **catalog search, metadata and
> 30 s previews** with a browser session token; full-length lossless playback needs a
> Widevine CDM and is out of scope for a simple add-on.

This is a step-by-step recipe for a Vercel-hosted ReChord add-on that serves **Amazon
Music**, modelled on the Tidal add-on. The add-on is a tiny HTTP service: ReChord talks
to it for search and for stream URLs, and the service talks to Amazon Music with your
account session.

> **Reality check.** Amazon Music has no public developer API for streaming an
> arbitrary account. As with the Tidal add-on, this wraps the **web player's private
> API** (`gql.music.amazon.com`) with the cookies of a signed-in browser session. That
> is why the token step below is the most important part, and why you must re-do it
> when Amazon expires the session.

---

## 0. The contract ReChord expects (copied from the Tidal template)

ReChord resolves an add-on base URL from its manifest and then calls exactly two
endpoints. Everything else is your choice.

`GET {base}/manifest.json`
```json
{
  "name": "Amazon Music",
  "url": "https://<your-project>.vercel.app",
  "version": "1.0.0",
  "resources": ["search", "stream"],
  "icon": "amazon"
}
```

`GET {base}/search?q=<query>&quality=HI_RES_LOSSLESS&title=<t>&artist=<a>&album=<al>&duration=<secs>`
```json
{
  "tracks": [
    {
      "id": "opaque-id-for-this-track",
      "title": "Song Title",
      "artist": "Artist",
      "album": "Album",
      "duration": 214.0,
      "artworkURL": "https://m.media-amazon.com/images/I/....jpg",
      "format": "FLAC",
      "audioQuality": "UHD"
    }
  ]
}
```
Errors are returned as `{ "error": "short_code", "message": "human readable" }`.

`GET {base}/stream/<id>?quality=HI_RES_LOSSLESS` (ReChord retries with `CD_16BIT`,
and appends `allow_lossy=1` only for interactive playback)
```json
{
  "url": "https://.../signed-audio-url",
  "format": "flac",
  "codec": "flac",
  "sampleRate": 96000,
  "bitDepth": 24,
  "bitrate": 2300000,
  "manifest": "none"
}
```
Return `"manifest": "dash"` with an `.mpd` URL if Amazon hands you a DASH manifest
instead of a progressive file. ReChord rejects non-`http(s)` URLs, and refuses lossy
streams for library playback unless the response is honestly labelled.

`id` is **your** opaque handle. Encode whatever you need to resolve the stream later
(Amazon track ASIN plus the quality hints, base64url `asin:title:artist` is plenty).

---

## 1. Prerequisites

- An Amazon Music account (Prime or Unlimited; HD/UHD needs the right tier to get FLAC).
- Node.js 20+ and `npm`.
- A Vercel account: `npm i -g vercel` then `vercel login`.
- A ReChord build with the Add-ons page (Settings -> Add-ons).
- A browser where you can sign in to `music.amazon.com` (Chrome/Edge/Firefox).

---

## 2. Generate the token (the Amazon session)

Amazon's web player authenticates with **cookies**, not a static API key. The server
needs the full cookie header of a signed-in session.

1. Open `https://music.amazon.com` in your browser and sign in.
2. Press `F12` -> **Network** tab. Tick **Preserve log**, clear the filter box (leave it
   empty) and pick the **Fetch/XHR** type filter.
3. Reload the page (`F5`) and click a song so the player loads data.
4. The list now shows the player's API calls. Look for the `gql.music.amazon.com`
   entries (Type shows `fetch` - that is just the JS API used, the response is JSON;
   open **Response** to confirm) and the `dmls/` catalog calls. Ignore their names.
5. Right-click one successful JSON request -> **Copy as cURL (bash)**.
6. Paste it into a text editor and take:
   - the request **URL** (this is your `ENDPOINT`, host `gql.music.amazon.com`) -
   - the whole `cookie:` header (everything after `-H 'cookie: '` up to the closing
     quote) - Amazon sets dozens of cookies (`session-id`, `ubid-main`, `at-main`,
     `x-main`, `sst-main`, ...). Keep them all,
   - any extra headers (`csrf-token`, `x-amzn-session-id`, ...),
   - the JSON **payload** (Copy -> Copy as fetch gives you the body shape).
7. Store the cookie string as a Vercel environment variable (never in the repo):
   ```bash
   vercel env add AMAZON_COOKIE production
   # paste the cookie header when prompted
   ```

**Token lifetime:** Amazon expires sessions after weeks (or immediately if you sign
out or change password). When search/stream start failing with 401/403, repeat steps
1-7. Keep a `AMAZON_COOKIE_1` fallback if you want rotation.

> Security: the cookie is a full account credential. Keep it only in Vercel env vars
> (encrypted at rest), never log it, and never return it from an endpoint.

---

## 3. Scaffold the project

```bash
mkdir rechord-amazon-addon && cd rechord-amazon-addon
npm init -y
npm i node-fetch@3        # only if you target Node < 18; Node 20 has fetch built-in
mkdir api
```

`vercel.json` - route the dynamic stream path to one function:
```json
{
  "rewrites": [
    { "source": "/manifest.json", "destination": "/api/manifest" },
    { "source": "/search", "destination": "/api/search" },
    { "source": "/stream/:id", "destination": "/api/stream?id=:id" }
  ]
}
```

### `api/manifest.js`
```js
export default function handler(req, res) {
  res.setHeader('Cache-Control', 'no-store');
  res.json({
    name: 'Amazon Music',
    url: `https://${req.headers.host}`,
    version: '1.0.0',
    resources: ['search', 'stream'],
    icon: 'amazon'
  });
}
```

### `api/amazon.js` - shared client
```js
const COOKIE = process.env.AMAZON_COOKIE || '';
const ENDPOINT = 'https://gql.music.amazon.com/...'; // use the URL you copied in section 2

export async function amazonGraphQL(query, variables) {
  if (!COOKIE) throw new Error('AMAZON_COOKIE is not set');
  const r = await fetch(ENDPOINT, {
    method: 'POST',
    headers: {
      'content-type': 'application/json',
      'cookie': COOKIE,
      // Copy any extra headers you saw in the cURL (csrf, x-amzn-session-id...).
      'user-agent': 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)'
    },
    body: JSON.stringify({ query, variables })
  });
  if (!r.ok) throw new Error(`Amazon HTTP ${r.status}`);
  const j = await r.json();
  if (j.errors) throw new Error(j.errors.map(e => e.message).join('; '));
  return j.data;
}
```

### `api/search.js`
```js
import { amazonGraphQL } from './amazon.js';

export default async function handler(req, res) {
  const q = (req.query.q || '').trim();
  if (!q) return res.json({ tracks: [] });
  try {
    // Search query shape: copy the one the web player sends (DevTools -> Payload).
    const data = await amazonGraphQL(SEARCH_QUERY, { query: q });
    const tracks = (data.searchResults?.results || []).map(it => ({
      id: Buffer.from(JSON.stringify({ asin: it.asin, title: it.title, artist: it.artist?.name })).toString('base64url'),
      title: it.title || '',
      artist: it.artist?.name || '',
      album: it.album?.name || '',
      duration: it.durationSecs || 0,
      artworkURL: it.image?.url || '',
      format: it.audioQuality === 'ULTRA_HD' ? 'FLAC' : it.audioQuality === 'HD' ? 'FLAC' : 'AAC',
      audioQuality: it.audioQuality || ''
    }));
    res.json({ tracks });
  } catch (e) {
    res.status(502).json({ error: 'amazon_search_failed', message: String(e.message || e) });
  }
}
```

### `api/stream.js`
```js
import { amazonGraphQL } from './amazon.js';

export default async function handler(req, res) {
  try {
    const { asin } = JSON.parse(Buffer.from(req.query.id, 'base64url').toString());
    // Stream query: the one the player uses when you press play (DevTools -> Payload).
    const data = await amazonGraphQL(STREAM_QUERY, { asin, quality: req.query.quality });
    const s = data.playback || {};
    if (!s.url) return res.status(404).json({ error: 'no_stream', message: 'Amazon returned no stream URL for this item.' });
    res.json({
      url: s.url,
      format: s.codec || 'flac',
      codec: s.codec || 'flac',
      sampleRate: s.sampleRate || 44100,
      bitDepth: s.bitDepth || 16,
      bitrate: s.bitrate || 0,
      manifest: s.manifestType === 'DASH' ? 'dash' : 'none'
    });
  } catch (e) {
    res.status(502).json({ error: 'amazon_stream_failed', message: String(e.message || e) });
  }
}
```

The two `QUERY` constants are the GraphQL documents the web player sends - copy them
verbatim from the DevTools request payload in section 2 (they are not stable API and
change over time, which is exactly why this add-on is a thin wrapper).

---

## 4. Test locally

```bash
vercel dev
# in another terminal:
curl "http://localhost:3000/manifest.json"
curl "http://localhost:3000/search?q=daft%20punk"
curl "http://localhost:3000/stream/<id-from-search>?quality=HI_RES_LOSSLESS"
```

Check: search returns tracks with non-empty ids, and stream returns an `http(s)` URL
that plays in a browser (Amazon URLs are signed and time-limited - do not cache them).

---

## 5. Deploy

```bash
vercel --prod
# set the cookie for the production environment first if you have not:
vercel env add AMAZON_COOKIE production
vercel --prod        # redeploy so the env var is baked in
```

Note the production URL, e.g. `https://rechord-amazon-addon.vercel.app`.

Optional `manifest.json` check:
```bash
curl https://rechord-amazon-addon.vercel.app/manifest.json
```

---

## 6. Register in ReChord

1. Settings -> Add-ons -> install from URL:
   `https://rechord-amazon-addon.vercel.app/manifest.json`
2. It appears as **Amazon Music** in the add-on list; drag it to the priority you want
   (above/below Tidal; ReChord tries them in order).
3. Search a song in Explore, or let library playback resolve through it.
4. If nothing resolves, open the add-on status in ReChord: it shows the HTTP error the
   server returned (401 -> refresh the cookie, 502 -> check Vercel logs).

---

## 7. Quality & etiquette

- Report `sampleRate`/`bitDepth` honestly: Amazon HD is 16/44.1 FLAC, Ultra HD up to
  24/192 FLAC, standard is lossy AAC/MP3. ReChord shows a Hi-Res badge only for
  >= 16-bit lossless, and refuses lossy library playback.
- Respect regional limits - some catalog items only stream in certain countries.
- Cache search responses for a few minutes (`Cache-Control: s-maxage=300`) but never
  cache stream URLs.
- The add-on is for your own account; do not redistribute the cookie.

---

## 8. Troubleshooting

| Symptom | Cause | Fix |
|---|---|---|
| `Amazon HTTP 401/403` | cookie expired or wrong region | redo section 2 |
| search works, stream 404 | stream GraphQL shape changed | re-copy the payload from DevTools |
| ReChord says "invalid JSON" | endpoint returned HTML (Vercel 404) | check `vercel.json` rewrites |
| stream rejected as lossy | Amazon served SD rendition | request the HD/UHD quality in the stream query |
| all tracks empty | search query field names changed | re-copy the search GraphQL document |
