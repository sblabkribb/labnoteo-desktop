import { describe, expect, it, vi } from 'vitest';
import { collectHandoff, writeUiHandoff } from '../handoff';

function storage(init: Record<string, string>): Storage {
  const m = new Map(Object.entries(init));
  return {
    get length() {
      return m.size;
    },
    clear: () => m.clear(),
    getItem: (k) => (m.has(k) ? (m.get(k) as string) : null),
    key: (i) => [...m.keys()][i] ?? null,
    removeItem: (k) => void m.delete(k),
    setItem: (k, v) => void m.set(k, String(v)),
  };
}

const ALL = {
  'labnoteo.theme': 'dark',
  'labnoteo.lang': 'en',
  'labnoteo-editor-mode': 'source',
  'labnoteo.recent.C:/v': '["a.md"]',
  'labnoteo-sidebar-tab:C:/v': 'files',
  'labnoteo.update.toasted': '0.2.8',
  'labnoteo.ui.layout': '{}',
  'labnoteo.recent.': 'x',
  other: 'x',
};

describe('Workbench hand-off of browser-storage settings', () => {
  it('collects only theme, language, editor mode, recent files and sidebar tabs', () => {
    expect(collectHandoff(storage(ALL))).toEqual({
      'labnoteo.theme': 'dark',
      'labnoteo.lang': 'en',
      'labnoteo-editor-mode': 'source',
      'labnoteo.recent.C:/v': '["a.md"]',
      'labnoteo-sidebar-tab:C:/v': 'files',
    });
  });

  it('sends them to ui_handoff_write and never throws', async () => {
    const invoke = vi.fn().mockResolvedValue(undefined);
    await writeUiHandoff(storage({ 'labnoteo.theme': 'light' }), invoke);
    expect(invoke).toHaveBeenCalledWith('ui_handoff_write', { entries: { 'labnoteo.theme': 'light' } });
    await expect(writeUiHandoff(storage({}), vi.fn().mockRejectedValue(new Error('x')))).resolves.toBeUndefined();
  });
});
