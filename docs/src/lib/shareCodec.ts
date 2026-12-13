// URL-safe base64 share codec & URL hydration helpers for Playground / IdeWorkbench / TryInPlayground.

export const VALID_BLOCK_NAME_RE = /^[A-Za-z_][A-Za-z0-9_]{0,63}$/;

export type ShareProfile = 'aoc' | 'core';

export interface SharePayload {
  code: string;
  input?: string;
  name?: string;
  title?: string;
  profile?: ShareProfile;
  files?: Record<string, string>;
}

export type ParsedShareUrl =
  | {
      kind: 'hash';
      code: string;
      input: string | null;
      blockName: string;
      title: string;
      profile: ShareProfile;
      files: Record<string, string>;
    }
  | {
      kind: 'preset';
      presetId: string;
    }
  | null;

export function encodeBase64Url(text: string): string {
  const bytes = new TextEncoder().encode(text);
  let binary = '';
  for (let i = 0; i < bytes.length; i++) {
    binary += String.fromCharCode(bytes[i]);
  }
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

export function decodeBase64Url(b64: string): string | null {
  try {
    const normalized = b64.replace(/-/g, '+').replace(/_/g, '/');
    const padded = normalized + '='.repeat((4 - (normalized.length % 4)) % 4);
    const binary = atob(padded);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i++) {
      bytes[i] = binary.charCodeAt(i);
    }
    return new TextDecoder().decode(bytes);
  } catch {
    return null;
  }
}

export function buildShareUrl(
  playgroundUrl: string,
  payload: SharePayload,
  origin: string = window.location.origin
): string {
  const url = new URL(playgroundUrl, origin);
  url.search = '';
  const params = new URLSearchParams();
  params.set('code', encodeBase64Url(payload.code));
  if (payload.input !== undefined) {
    params.set('input', encodeBase64Url(payload.input));
  }
  if (payload.name) {
    params.set('name', payload.name);
  }
  if (payload.title) {
    params.set('title', payload.title);
  }
  if (payload.profile && payload.profile !== 'aoc') {
    params.set('profile', payload.profile);
  }
  if (payload.files && Object.keys(payload.files).length > 0) {
    params.set('files', encodeBase64Url(JSON.stringify(payload.files)));
  }
  url.hash = params.toString();
  return url.toString();
}

export function buildPresetHref(playgroundUrl: string, presetId: string): string {
  return `${playgroundUrl}?preset=${encodeURIComponent(presetId)}`;
}

export function parseShareUrl(
  loc: Pick<Location, 'hash' | 'search'> = window.location
): ParsedShareUrl {
  const hash = loc.hash.replace(/^#/, '');
  if (hash) {
    const hp = new URLSearchParams(hash);
    const encCode = hp.get('code');
    if (encCode !== null) {
      const decodedCode = decodeBase64Url(encCode);
      if (decodedCode !== null) {
        const encInput = hp.get('input');
        const decodedInput = encInput !== null ? decodeBase64Url(encInput) : null;
        const rawName = (hp.get('name') || '').trim();
        const blockName = VALID_BLOCK_NAME_RE.test(rawName) ? rawName : 'solution';
        const title = (hp.get('title') || '')
          .replace(/[\u0000-\u001f\u007f]/g, '')
          .trim()
          .slice(0, 120);
        const rawProfile = hp.get('profile');
        const profile: ShareProfile = rawProfile === 'core' ? 'core' : 'aoc';
        let files: Record<string, string> = {};
        const encFiles = hp.get('files');
        if (encFiles !== null) {
          const decodedFiles = decodeBase64Url(encFiles);
          if (decodedFiles) {
            try {
              const parsedFiles = JSON.parse(decodedFiles) as unknown;
              if (parsedFiles && typeof parsedFiles === 'object' && !Array.isArray(parsedFiles)) {
                for (const [k, v] of Object.entries(parsedFiles)) {
                  if (typeof v === 'string' && k.trim()) {
                    files[k] = v;
                  }
                }
              }
            } catch {
              files = {};
            }
          }
        }
        return {
          kind: 'hash',
          code: decodedCode,
          input: decodedInput,
          blockName,
          title,
          profile,
          files,
        };
      }
    }
  }

  const qp = new URLSearchParams(loc.search);
  const presetId = qp.get('preset') || qp.get('example');
  if (presetId) {
    return {
      kind: 'preset',
      presetId,
    };
  }

  return null;
}
