import { api, ProtocolError } from './api/index';
import { t } from './overview';

export type Access = {
  channels: boolean; create_channels: boolean; update_channels: boolean;
  posts: boolean; create_posts: boolean; publish: boolean;
};
export type ClickReport = {
  enabled: boolean;
  report: {total:number;links:number;channels:{id:string;clicks:number}[];posts:{id:string;label:string;clicks:number}[]};
};
export type Status = { tracking_base?:string|null; access: Access; channels_needing_attention: number; custom_http: boolean; stored_secrets?: boolean };
export type Adapter = { kind: string; max_text: number; max_caption: number; can_delete: boolean };
export type Channel = {
  adapter?: Adapter;
  id: string; name: string; kind: string; status: string; account_label?: string;
  config: { max_characters?: number }; last_error?: string;
};
export type Post = {
  id: string; body: string; status: string; channel_ids: string[]; link?: string;
  media: { url: string; alt?: string }[]; publish_at?: string; created_at: string;
  source_collection?: string; source_item?: string; decision_note?: string;
};
export type Delivery = {
  id: string; channel_id: string; state: string; attempt: number; external_url?: string;
  last_error?: string; last_error_class?: string; ambiguous?: boolean; unpublished_at?: string;
  next_attempt_at?: string;
};
export type Detail = Post & { deliveries: Delivery[] };
export type Attempt = {
  attempt: number; started_at: string; node: string; outcome: string; http_status?: number; message?: string;
};

export async function omni<T>(path: string, method = 'GET', body?: unknown, query?: Record<string,string>) {
  const result = await api.request(method, '/omni/' + path, { body, query });
  if (!result.body || typeof result.body !== 'object' || !('data' in result.body)) {
    throw new ProtocolError('Missing Omni response data');
  }
  return result.body.data as T;
}

export async function listChannels() {
  const adapters = await omni<Adapter[]>('integrations');
  const all: Channel[] = [];
  for (;;) {
    const rows = await omni<Channel[]>('channels', 'GET', undefined, { limit: '100', offset: String(all.length) });
    for (const row of rows) all.push({ ...row, adapter: adapters.find(a => a.kind === row.kind) });
    if (rows.length < 100) return all;
  }
}

export const platforms = [
  { kind: 'telegram', name: 'Telegram', key: 'chat_id', field: t('Chat ID'), token: 'bot_token' },
  { kind: 'facebook', name: 'Facebook', key: 'page_id', field: t('Page ID'), token: 'page_access_token' },
  { kind: 'mastodon', name: 'Mastodon', key: 'instance_url', field: t('Instance URL') },
  { kind: 'linkedin', name: 'LinkedIn', key: 'author', field: t('Member URN') },
  { kind: 'x', name: 'X' },
  { kind: 'zalo', name: 'Zalo', key: 'user_id', field: t('Recipient user ID') },
  { kind: 'youtube', name: 'YouTube', key: 'privacy', field: t('Video privacy'), choices: ['private','unlisted','public'] },
  { kind: 'tiktok', name: 'TikTok', key: 'privacy', field: t('Creator-approved privacy'), choices: ['SELF_ONLY','MUTUAL_FOLLOW_FRIENDS','FOLLOWER_OF_CREATOR','PUBLIC_TO_EVERYONE'] }
];

export function limit(channel: Channel, media: boolean) {
  if (channel.kind === 'mastodon' && channel.config.max_characters) return channel.config.max_characters;
  return (media ? channel.adapter?.max_caption : channel.adapter?.max_text) ?? 20000;
}

export function safeLink(value?: string) {
  if (!value) return;
  try {
    const url = new URL(value);
    if (['http:', 'https:'].includes(url.protocol) && !url.username && !url.password) return url.href;
  } catch { /* A malformed platform receipt is not a link. */ }
}

export function uncertain(d: Delivery) {
  return d.ambiguous || d.last_error_class === 'outcome_unknown';
}
