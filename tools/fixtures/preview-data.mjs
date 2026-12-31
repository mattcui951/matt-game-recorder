// Made-up matches, settings and pictures for the browser preview tests. No real library data.
// The match rows and event dice must not change: timeline-groups-1.2.7.json was recorded from them.
const G = 'League of Legends';
const CHAMPS = [['Ahri', '#c77dff'], ['Jinx', '#4cc9f0'], ['Garen', '#ffd166'], ['LeeSin', '#ef476f'], ['Lux', '#ffe8a3'], ['Thresh', '#06d6a0'], ['Yasuo', '#8ecae6'], ['MissFortune', '#ff6b6b'], ['KogMaw', '#95d5b2'], ['Orianna', '#a2d2ff']];
const day = (d, h, m) => new Date(2026, 11, 30 - d, h, m).toISOString();
// days ago, hour, minute, champion, K, D, A, result, mode, minutes
const ROWS = [[0, 20, 14, 'Ahri', 12, 3, 9, 'win', 'CLASSIC', 31.4], [0, 19, 22, 'Jinx', 7, 8, 11, 'loss', 'ARAM', 19.8], [1, 22, 41, 'LeeSin', 4, 6, 17, 'win', 'CLASSIC', 34.9], [1, 21, 50, 'Garen', 9, 2, 5, 'win', 'CLASSIC', 27.2], [1, 20, 58, 'Yasuo', 15, 11, 8, 'loss', 'ARAM', 22.6], [3, 23, 5, 'MissFortune', 21, 7, 14, 'win', 'KIWI', 18.3], [3, 22, 20, 'Orianna', 6, 4, 12, 'win', 'CLASSIC', 38.1], [4, 21, 12, 'Thresh', 1, 5, 24, 'loss', 'CLASSIC', 29.7], [9, 20, 30, 'KogMaw', 10, 6, 9, 'win', 'CLASSIC', 33.3], [12, 19, 45, 'Lux', 8, 9, 13, 'loss', 'ARAM', 21.1], [33, 21, 10, 'Ahri', 5, 5, 10, 'win', 'CLASSIC', 30.2], [36, 22, 2, 'Jinx', 11, 4, 6, 'win', 'CLASSIC', 28.8], [62, 20, 40, 'Garen', 3, 7, 9, 'loss', 'CLASSIC', 26.4], [70, 21, 33, 'Lux', 14, 6, 18, 'win', 'ARAM', 20.9]];

export function library() {
  let seed = 7;
  const rnd = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  const sessions = [];
  const recordings = [];
  ROWS.forEach((r, i) => {
    const [d, h, m, champ, k, de, a, result, mode, min] = r;
    const id = 's' + i;
    const start = day(d, h, m);
    const dur = min * 60;
    const no = String(((14 - i) % 9) + 1).padStart(2, '0');
    sessions.push({ id, game: G, title: 'Match ' + no, startedAt: start, endedAt: new Date(+new Date(start) + dur * 1000).toISOString(), champion: champ, championKey: champ, kda: { kills: k, deaths: de, assists: a }, result, gameMode: mode, captureMode: 'match', relDir: 'm/' + id });
    const ev = [];
    const push = (kind, n, label) => {
      for (let j = 0; j < n; j++) {
        const other = CHAMPS[Math.floor(rnd() * CHAMPS.length)][0];
        ev.push({ t: 60 + rnd() * (dur - 120), kind, label: label || kind, before: 10, after: 5, ...(['kill', 'death', 'assist'].includes(kind) ? { champion: other, label: (kind === 'kill' ? 'Killed ' : kind === 'death' ? 'Killed by ' : 'Assist on ') + other } : {}) });
      }
    };
    push('kill', Math.min(k, 9));
    push('death', Math.min(de, 6));
    push('assist', Math.min(a, 8));
    push('turret', 2 + (i % 3), 'Turret destroyed');
    push('dragon', 1 + (i % 3), 'Fire Drake');
    push('baron', i % 2, 'Baron Nashor');
    push('inhibitor', i % 2, 'Inhibitor destroyed');
    if (i % 4 === 2) push('herald', 1, 'Rift Herald');
    if (k > 8) ev.push({ t: dur * 0.55, kind: 'multikill', label: 'Triple Kill', multi: 3, span: 14, before: 10, after: 5 });
    if (k > 14) ev.push({ t: dur * 0.8, kind: 'multikill', label: 'Quadra Kill', multi: 4, span: 20, before: 10, after: 5 });
    // Names in other scripts must stay visible with any font.
    if (i === 0) ['星夜长风', '夜の猫', '달빛여우', 'Ночной Кот'].forEach((n, j) => ev.push({ t: 200 + j * 330, kind: 'kill', label: 'Killed ' + n, before: 10, after: 5 }));
    if (result === 'win') ev.push({ t: dur - 2, kind: 'victory', label: 'Victory', before: 10, after: 1 });
    ev.sort((p, q) => p.t - q.t);
    const base = { sessionId: id, thumb: 't.svg', createdAt: start, width: 2580, height: 1080, fps: 60, codec: 'av1', events: [], relDir: 'm/' + id, favorite: false };
    recordings.push({ ...base, id: 'r' + i, kind: 'match', title: 'Match ' + no, file: 'v.mp4', duration: dur, size: min * 62e6 * (0.8 + rnd() * 0.5), events: ev, apm: Array.from({ length: Math.floor(dur) }, (_, s) => Math.round(3 + 3 * Math.sin(s / 70) + rnd() * 3)), favorite: i % 5 === 0 });
    if (i % 3 === 0) recordings.push({ ...base, id: 'c' + i, kind: 'clip', title: 'Match ' + no + ' clip', file: 'v.mp4', duration: 18, size: 31e6, favorite: i === 0 });
    if (i % 4 === 0) recordings.push({ ...base, id: 'x' + i, kind: 'supercut', title: 'Match ' + no + ' supercut', file: 'v.mp4', duration: 94, size: 150e6 });
  });
  // Highlight clips carry their time in the match, which their title shows.
  recordings.push({ id: 'h0', sessionId: 's0', kind: 'highlight', title: 'Match 06', file: 'v.mp4', thumb: 't.svg', createdAt: day(0, 20, 15), duration: 24, size: 42e6, width: 2580, height: 1080, fps: 60, codec: 'av1', favorite: true, matchStart: 754, events: [{ t: 10, kind: 'kill', label: 'Killed Lux', champion: 'Lux', before: 10, after: 5 }], relDir: 'm/s0' });
  for (const i of [1, 2, 3]) recordings.push({ id: 'd' + i, sessionId: 's' + (i + 3), kind: 'clip', title: 'Match 0' + i + ' clip', file: 'v.mp4', thumb: 't.svg', createdAt: day(i + 1, 20, 10), duration: 22, size: 40e6, width: 1920, height: 1080, fps: 60, codec: 'av1', favorite: false, events: [], deletedAt: day(i - 1, 12, 0), originalDir: G + '/x', relDir: 'm/s' + (i + 3) });
  return { sessions, recordings };
}

/** The hardest match for the layout: every kind of event, many of each. Changes `lib` in place. */
export function fillEveryKind(lib) {
  const r = lib.recordings.find((x) => x.id === 'r0');
  const kinds = ['kill', 'death', 'assist', 'ultimate', 'turret', 'inhibitor', 'dragon', 'herald', 'baron', 'bookmark'];
  const labels = { inhibitor: 'Inhibitor destroyed', herald: 'Rift Herald', baron: 'Baron Nashor', ultimate: 'Ultimate', bookmark: 'Bookmark', turret: 'Turret destroyed', dragon: 'Fire Drake' };
  let z = 11;
  const rnd = () => (z = (z * 16807) % 2147483647) / 2147483647;
  for (const kind of kinds) for (let i = r.events.filter((e) => e.kind === kind).length; i < 12; i++) r.events.push({ t: 60 + rnd() * (r.duration - 120), kind, label: labels[kind] ?? kind, before: 10, after: 5 });
  r.events.sort((a, b) => a.t - b.t);
  return lib;
}

const EVENT_KINDS = ['victory', 'kill', 'death', 'assist', 'ultimate', 'baron', 'dragon', 'herald', 'turret', 'inhibitor'];

export function settings() {
  return {
    // The UI fills in the defaults for whatever is missing here.
    appearance: {},
    ui: { libraryView: 'table', showApm: false, volume: 1, timelineFilter: [], zoom: 100 },
    general: { captureOwnWindows: false, captureNotifications: false, discordPresence: false, discordAppId: '', watermark: false, startWithWindows: true, layout: 'art', language: 'zh-CN', checkUpdates: true },
    video: { preset: 'high', resolution: 1080, bitrateKbps: 8000, fps: 60, force169: false, cropMode: 'fit', encoder: 'av1_nvenc', encoderPreset: 'default', buffer: 'ram' },
    audio: { systemEnabled: true, systemDevice: 'default', systemVolume: 100, micEnabled: true, micDevice: 'default', micVolume: 80, gameOnly: true, micMono: false },
    webcam: { enabled: false, device: '', mode: 'always' },
    screenRecorder: { captureCursor: true, showBorder: true, display: 0, hotkeyToggle: 'Ctrl+F4', hotkeyBookmark: 'F8', bookmarkBefore: 20, bookmarkAfter: 0 },
    storage: { mode: 'auto', limitGb: 500, ageLimitEnabled: false, ageLimitMonths: 6, keepDeletedDays: 3, mediaFolder: 'D:\\Recordings\\Matt Game Recorder', lowSpaceMatches: 5, whenLow: 'warn' },
    notifications: { sessionStart: true, matchStart: true, matchEnd: true, manualCapture: true, gameEventCapture: true, enabled: true, lowSpace: true },
    games: {
      lol: {
        enabled: true, openAppOnEnd: true, dashboardOnSecondary: true, collectApm: true, captureCursor: true, captureMode: 'match', noEvents: 'match',
        events: Object.fromEntries(EVENT_KINDS.map((k) => [k, true])),
        timing: Object.fromEntries(EVENT_KINDS.map((k) => [k, { before: 12, after: 8 }])),
        hotkeys: { bookmarkToggle: 'Ctrl+F4', bookmarkToggleBefore: 5, placeBookmark: 'F8', placeBefore: 20, placeAfter: 0, screenshot: 'Ctrl+F2', toggleApp: 'Ctrl+O', toggleWebcam: 'Ctrl+F10', toggleDashboard: 'Ctrl+F11', dashboardLayout: 'Ctrl+L', ultimateKey: 'R' },
      },
      tft: { enabled: false, openAppOnEnd: true },
    },
  };
}

export const IDLE = { state: 'idle', elapsed: 0, eventsStatus: 'idle', events: [], clipsSaved: 0, bookmarking: false, screenRecording: false, screenElapsed: 0, apm: 0 };

/** A match being recorded, for the dashboard. */
export const live = () => ({ ...IDLE, state: 'recording', game: G, mode: 'match', sessionId: 's0', title: 'Match 06', elapsed: 1124, champion: 'Ahri', championKey: 'Ahri', kda: { kills: 12, deaths: 3, assists: 9 }, eventsStatus: 'good', events: library().recordings[0].events.slice(0, 16), apm: 248 });

export function projects() {
  const clip = (id, recordingId, start, end) => ({ id, recordingId, start, end, crop: 'fit', volume: 100 });
  return [
    { id: 'p1', name: 'Project 1', createdAt: day(1, 12, 0), updatedAt: day(0, 12, 0), aspect: '16:9', volume: 100, protect: true, watermark: false, media: ['r0', 'r2', 'r5'], clips: [clip('a', 'r0', 200, 226), clip('b', 'r2', 500, 518), clip('c', 'r5', 300, 331)] },
    { id: 'p2', name: 'Project 2', createdAt: day(5, 12, 0), updatedAt: day(4, 12, 0), aspect: '9:16', volume: 100, protect: false, watermark: false, media: ['r3'], clips: [clip('a', 'r3', 100, 130)] },
  ];
}

export const FONTS = ['Arial', 'Bahnschrift', 'Calibri', 'Candara', 'DengXian', 'Georgia', 'Malgun Gothic', 'Microsoft JhengHei UI', 'Microsoft YaHei UI', 'Noto Sans SC', 'Segoe UI', 'Segoe UI Variable Text', 'SimHei', 'Tahoma', 'Trebuchet MS', 'Verdana', 'Yu Gothic UI'];

const hash = (s) => [...s].reduce((a, c) => (a * 31 + c.charCodeAt(0)) >>> 0, 7);

/** A stand-in for a video thumbnail or champion splash. */
export function scene(name) {
  const w = 1280;
  const h = 536;
  let z = hash(name) % 2147483647 || 1;
  const r = () => (z = (z * 16807) % 2147483647) / 2147483647;
  const hue = Math.floor(r() * 360);
  let shapes = '';
  for (let i = 0; i < 16; i++) {
    const x = r() * w;
    const y = h * (0.25 + r() * 0.75);
    const q = 36 + r() * 120;
    shapes += `<ellipse cx="${x}" cy="${y}" rx="${q * 1.6}" ry="${q * 0.55}" fill="hsl(${hue + r() * 70},${30 + r() * 25}%,${16 + r() * 20}%)"/>`;
  }
  for (let i = 0; i < 5; i++) shapes += `<circle cx="${w * (0.25 + r() * 0.5)}" cy="${h * (0.35 + r() * 0.4)}" r="${8 + r() * 10}" fill="hsl(${r() * 360},75%,68%)"/>`;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" preserveAspectRatio="xMidYMid slice"><defs><radialGradient id="g"><stop offset="0" stop-color="hsl(${hue + 25},38%,34%)"/><stop offset="1" stop-color="hsl(${hue},34%,11%)"/></radialGradient></defs><rect width="${w}" height="${h}" fill="url(#g)"/>${shapes}</svg>`;
}

/** A stand-in for a champion icon. */
export function championIcon(key) {
  const color = (CHAMPS.find((c) => c[0] === key) ?? CHAMPS[0])[1];
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" fill="#1c1a2b"/><circle cx="32" cy="26" r="13" fill="${color}"/><path d="M8 66c2-20 14-26 24-26s22 6 24 26z" fill="${color}" opacity=".6"/><circle cx="${14 + (hash(key) % 36)}" cy="12" r="5" fill="#fff" opacity=".35"/></svg>`;
}
