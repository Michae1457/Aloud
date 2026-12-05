import {
  ApiRequestError,
  QUOTA_EXCEEDED_NOTICE,
  getApiClient,
  officialShellFeedback,
} from '@/api';
import { useAppStore } from '@/store/app';
import { usePlaybackStore } from '@/store/playback';
import type { Track } from '@/types';

/**
 * Advisory catalog list signal (`visible` / `playFlag` / `plLevel`).
 * Must not hard-block official play or queue — final entitlement is ncm-cli play.
 */
export function isOfficialTrackPlayable(track: Track): boolean {
  return track.playable !== false;
}

export type OfficialFailure = 'quota' | 'relogin' | 'other';

/** Put the engineering-plan sentence on the player bar. Does not call another API. */
export function noteOfficialFailure(error: unknown): OfficialFailure {
  const feedback = officialShellFeedback(error);
  const quota =
    (error instanceof ApiRequestError && error.code === 'QUOTA_EXCEEDED') ||
    feedback?.message === QUOTA_EXCEEDED_NOTICE;
  if (feedback) {
    useAppStore.getState().setPlayerNotice(feedback.message, feedback.action ?? null);
  } else if (error instanceof ApiRequestError) {
    useAppStore.getState().setPlayerNotice(error.message, null);
  } else {
    useAppStore.getState().setPlayerNotice('官方请求失败。', null);
  }
  if (quota) return 'quota';
  if (feedback?.action === 'relogin') return 'relogin';
  return 'other';
}

/**
 * POST /v1/official-player/play.
 * List playable=false is advisory only — still attempt official play.
 * The client refuses to start official audio over the file layer.
 */
export async function playOfficialTrack(track: Track): Promise<OfficialFailure | 'ok' | 'blocked'> {
  const api = getApiClient();
  try {
    await api.player.playTrack(track.id, track.sourceId);
    useAppStore.getState().setActiveEngine('official');
    const [state, queue] = await Promise.all([
      api.player.getState(),
      api.queue.getQueue(),
    ]);
    usePlaybackStore.getState().setState(state);
    usePlaybackStore.getState().setQueue(queue);
    return 'ok';
  } catch (error) {
    return noteOfficialFailure(error);
  }
}

/** POST /v1/official-player/queue/add. List playable=false is advisory — still attempt. */
export async function enqueueOfficialTrack(track: Track): Promise<OfficialFailure | 'ok' | 'blocked'> {
  const api = getApiClient();
  try {
    await api.queue.addToQueue(track.id);
    usePlaybackStore.getState().setQueue(await api.queue.getQueue());
    return 'ok';
  } catch (error) {
    return noteOfficialFailure(error);
  }
}

/** Strip LRC timestamps so the hero column shows lyric lines. */
export function formatLyricText(raw: string): string {
  const lines = raw.split(/\r?\n/).map((line) =>
    line
      .replace(/(?:\[[0-9]{2}:[0-9]{2}(?:[.:][0-9]{1,3})?\])+/g, '')
      .replace(/^\[[a-zA-Z]+:[^\]]*\]\s*/, '')
      .trimEnd()
  );
  const kept: string[] = [];
  for (const line of lines) {
    if (line.trim() === '') {
      if (kept.length > 0 && kept[kept.length - 1] !== '') kept.push('');
      continue;
    }
    kept.push(line.trim());
  }
  return kept.join('\n').trim();
}
