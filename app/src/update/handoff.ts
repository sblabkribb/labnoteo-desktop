import { invoke as tauriInvoke } from '@tauri-apps/api/core';

/**
 * Biofoundry Workbench 로 옮길 때 함께 가는 이 PC 의 브라우저 저장소 설정(테마, 언어, 편집 모드, 최근 파일,
 * 보관함별 왼쪽 탭). 이 앱만 읽을 수 있어서 Rust 가 settings.json 옆 ui-handoff.json 에 적어 두고, Workbench 가
 * 처음 켜질 때 가져간다(bridge.rs). 켤 때와 Workbench 를 설치하기 직전에 적는다. 실패해도 업데이트는 그대로 간다.
 */
export const HANDOFF_KEYS = ['labnoteo.theme', 'labnoteo.lang', 'labnoteo-editor-mode'];
export const HANDOFF_PREFIXES = ['labnoteo.recent.', 'labnoteo-sidebar-tab:'];

type Invoke = (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;

/** 넘길 키와 값만 모은다. */
export function collectHandoff(store: Storage): Record<string, string> {
  const out: Record<string, string> = {};
  for (let i = 0; i < store.length; i += 1) {
    const k = store.key(i);
    if (k === null) continue;
    if (!HANDOFF_KEYS.includes(k) && !HANDOFF_PREFIXES.some((p) => k.startsWith(p) && k.length > p.length)) continue;
    const v = store.getItem(k);
    if (v !== null) out[k] = v;
  }
  return out;
}

export async function writeUiHandoff(store: Storage = localStorage, invoke: Invoke = tauriInvoke as Invoke): Promise<void> {
  try {
    await invoke('ui_handoff_write', { entries: collectHandoff(store) });
  } catch {
    // 못 적었으면 Workbench 는 기본 테마와 언어로 뜬다. 설정 파일과 키는 따로 옮겨진다.
  }
}
