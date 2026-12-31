// Dev-only: lets the UI run in a plain browser tab for visual checks.
// Open http://localhost:1430/?media=<url from %APPDATA%/Matt Game Recorder/dev-media-url.txt>
// Reads come from the running app's debug-only JSON endpoints; writes are no-ops.
// Add &platform=macos to see the macOS variant of the UI.
import { emit } from '@tauri-apps/api/event';
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';
import { version } from '../../package.json';
import type { Project } from '../lib/types';

const params = new URLSearchParams(location.search);
const media = params.get('media') ?? '';
const platform = params.get('platform') === 'macos' ? 'macos' : 'windows';
const dev = (what: string) => fetch(`${media}dev/${what}`).then((r) => r.json());
const idleUpdate = { phase: 'idle', version: null, progress: null, error: null, checkedAt: null };

// Projects live in memory here, so the editor can be tried without the backend.
const projects: Project[] = [];
const uid = () => Math.random().toString(16).slice(2, 10);

mockWindows('main');
mockIPC(
  async (cmd, args) => {
    const a = (args ?? {}) as Record<string, unknown>;
    switch (cmd) {
      case 'bootstrap': {
        const settings = await dev('settings');
        // Older preview fixtures predate the native TFT defaults.
        settings.games.tft ??= { enabled: false, openAppOnEnd: true };
        return { settings, mediaUrl: media, version, status: await dev('status'), systemLanguage: 'en', platform, update: idleUpdate, updatedFrom: null };
      }
      case 'permissions':
        return platform === 'macos' ? { screen: true, input: false } : null;
      case 'check_update':
        return idleUpdate;
      case 'import_cpu_assist':
        return { on: false, available: false, speedup: null, measuring: false };
      // Made-up names in the layout tests; the app's debug endpoints have no font list.
      case 'system_fonts':
        return dev('fonts').catch(() => []);
      case 'champion_names':
        return {};
      case 'get_library':
        return dev('library');
      case 'get_status':
        return dev('status');
      case 'list_projects':
        return [...(await dev('projects')), ...projects];
      case 'get_project':
        return [...(await dev('projects')), ...projects].find((p: { id: string }) => p.id === a.id);
      case 'create_project': {
        const clips = ((a.clips ?? []) as { recordingId: string; start: number; end: number }[]).map((c) => ({ id: uid(), crop: 'fit' as const, volume: 100, ...c }));
        const now = new Date().toISOString();
        const p: Project = { id: uid(), name: 'Project ' + (projects.length + 1), createdAt: now, updatedAt: now, aspect: '16:9', volume: 100, protect: false, watermark: false, media: [...new Set(clips.map((c) => c.recordingId))], clips };
        projects.push(p);
        return p;
      }
      case 'save_project': {
        const p = a.project as Project;
        const i = projects.findIndex((x) => x.id === p.id);
        if (i >= 0) projects[i] = p;
        return p;
      }
      case 'delete_project':
        projects.splice(0, projects.length, ...projects.filter((x) => x.id !== a.id));
        return null;
      case 'disk_info': {
        // Sample drive figures; the library size is the real one, so the Storage page and the
        // disk popover agree with the library summary.
        const lib = await dev('library');
        const size = lib.recordings.reduce((a: number, r: { size: number }) => a + r.size, 0);
        const media = (await dev('settings')).storage.mediaFolder;
        // `&room=4` makes the drive hold only that many more matches.
        const room = params.has('room') ? Number(params.get('room')) : null;
        return {
          free: room === null ? 1.62e12 : (room + 1.5) * 5.9e9,
          total: 2.0e12,
          library: size,
          level: room === null ? 'ok' : room <= 1 ? 'critical' : 'low',
          matchesLeft: room ?? 270,
          estimate: 5.9e9,
          smaller: { bitrateKbps: 5000, estimate: 3.8e9 },
          drive: 'D:',
          freeAll: room === null ? 1.62e12 : (room + 1.5) * 5.9e9,
          // `&unknown` is a drive that cannot be measured.
          ...(params.has('unknown') ? { free: null, total: null, freeAll: null, level: 'unknown', matchesLeft: null } : {}),
          libraryHere: size,
          // `&folders=2` adds a second folder, `&folders=missing` one that is not connected.
          folders: [
            { path: media, drive: 'D:', connected: true, free: params.has('unknown') ? null : room === null ? 1.62e12 : (room + 1.5) * 5.9e9, matchesLeft: params.has('unknown') ? null : (room ?? 270), recordings: lib.recordings.length, bytes: size, main: true },
            ...(params.has('folders') ? [{ path: 'E:\\Game recordings', drive: 'E:', connected: params.get('folders') !== 'missing', free: 4.2e11, matchesLeft: 70, recordings: 12, bytes: 3.1e10, main: false }] : []),
          ],
        };
      }
      case 'list_devices':
        return {
          audio: { outputs: [{ id: 'spk', name: 'Speakers (Realtek(R) Audio)' }], inputs: [{ id: 'mic', name: 'Microphone (PM450 USB Microphone)' }] },
          webcams: [],
          monitors: [{ index: 0, handle: 1, name: 'DISPLAY1', primary: true, width: 3440, height: 1440 }, { index: 1, handle: 2, name: 'DISPLAY2', primary: false, width: 2560, height: 1080 }],
          encoders: [
            { id: 'av1_nvenc', label: 'NVIDIA NVENC AV1 (GPU, smallest files)', available: true },
            { id: 'hevc_nvenc', label: 'NVIDIA NVENC HEVC (GPU)', available: true },
            { id: 'h264_nvenc', label: 'NVIDIA NVENC H.264 (GPU, most compatible)', available: true },
            { id: 'av1_amf', label: 'AMD AMF AV1 (GPU)', available: false },
          ],
        };
      case 'get_sprite': {
        const lib = await dev('library');
        const r = lib.recordings.find((x: { id: string }) => x.id === a.id);
        return r ? `.cache/sprites/${r.id}.jpg` : null;
      }
      case 'ensure_art':
        return true;
      case 'list_jobs':
        return dev('jobs');
      case 'pause_job':
        return fetch(`${media}dev/${a.paused ? 'pause' : 'resume'}?${a.id}`).then(() => null);
      case 'scan_outplayed':
        return { folder: 'D:\\outplayed\\Outplayed', files: 312, bytes: 4.47e11, withEvents: 286, alreadyImported: 27, deletedAfterImport: 2 };
      case 'plugin:event|listen':
        return 0;
      default:
        console.info('[preview] ignored', cmd, a);
        return null;
    }
  },
  { shouldMockEvents: true },
);

// Keep the status live like the real app does.
setInterval(async () => {
  emit('status', await dev('status'));
  for (const j of await dev('jobs')) emit('job', j);
}, 1000);
