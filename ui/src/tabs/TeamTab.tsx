import React, { useEffect, useState } from "react";
import {
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Copy,
  Dices,
  Eye,
  Plug,
  Radio,
  RotateCcw,
  Save,
  ShieldCheck,
  Users,
  AlertTriangle,
} from "lucide-react";
import { api } from "../api";
import type { AppSnapshotDto, OverlayColor } from "../types";
import {
  Button,
  ColorPicker,
  SectionCard,
  TextInput,
  Toggle,
  colorHex,
} from "../components/ui";

interface TeamTabProps {
  snapshot: AppSnapshotDto;
  isDark: boolean;
  onRefresh: () => void;
}

export const TeamTab: React.FC<TeamTabProps> = ({ snapshot, isDark, onRefresh }) => {
  const s = snapshot.settings;
  const team = snapshot.team;

  const [roomDraft, setRoomDraft] = useState(s.team_room_code);
  const [callsignDraft, setCallsignDraft] = useState(s.team_callsign);
  const [urlDraft, setUrlDraft] = useState(s.team_firebase_url);
  const [apiKeyDraft, setApiKeyDraft] = useState(s.team_firebase_api_key);
  const [advancedOpen, setAdvancedOpen] = useState(!team.server_ready);

  // Sync drafts if external update changes settings
  useEffect(() => {
    setRoomDraft(s.team_room_code);
  }, [s.team_room_code]);

  useEffect(() => {
    setCallsignDraft(s.team_callsign);
  }, [s.team_callsign]);

  useEffect(() => {
    setUrlDraft(s.team_firebase_url);
  }, [s.team_firebase_url]);

  useEffect(() => {
    setApiKeyDraft(s.team_firebase_api_key);
  }, [s.team_firebase_api_key]);

  const pinValid = /^\d{4}$/.test(roomDraft.trim());
  const urlInvalid =
    urlDraft.trim().length > 0 && !urlDraft.trim().startsWith("https://");
  const channelDirty =
    s.team_room_code !== roomDraft.trim() || s.team_callsign !== callsignDraft.trim();

  const persistTeam = async (overrides?: {
    enabled?: boolean;
    room_code?: string;
    callsign?: string;
    color?: OverlayColor;
    warn_on_overlap?: boolean;
    auto_pin_high_priority?: boolean;
    breadcrumb_ttl_hours?: number;
    firebase_url?: string;
    firebase_api_key?: string;
    status_msg?: string | null;
  }) => {
    await api.saveTeamSettings({
      enabled: overrides?.enabled ?? s.team_sync_enabled,
      room_code: overrides?.room_code ?? roomDraft,
      callsign: overrides?.callsign ?? callsignDraft,
      color: overrides?.color ?? s.team_color,
      warn_on_overlap: overrides?.warn_on_overlap ?? s.team_warn_on_overlap,
      auto_pin_high_priority:
        overrides?.auto_pin_high_priority ?? s.team_auto_pin_high_priority,
      breadcrumb_ttl_hours:
        overrides?.breadcrumb_ttl_hours ?? s.team_breadcrumb_ttl_hours,
      firebase_url: overrides?.firebase_url ?? urlDraft,
      firebase_api_key: overrides?.firebase_api_key ?? apiKeyDraft,
      status_msg: overrides?.status_msg ?? null,
    });
    onRefresh();
  };

  return (
    <div className="flex flex-col gap-3 h-full min-h-0 overflow-y-auto pr-0.5">
      {/* 1. Primary 4-Digit Channel Card */}
      <SectionCard
        title="Team Tracking & 4-Digit Channel"
        subtitle="Share live minimap breadcrumbs and broadcast POIs with everyone on your 4-digit channel"
        right={
          team.server_ready ? (
            <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/12 px-2 py-0.5 text-[11px] font-medium text-emerald-500">
              <CheckCircle2 className="h-3 w-3" />
              {team.has_custom_server ? "Custom Server" : "Built-In Server Ready"}
            </span>
          ) : (
            <span className="inline-flex items-center gap-1 rounded-full bg-amber-500/12 px-2 py-0.5 text-[11px] font-medium text-amber-500">
              <AlertTriangle className="h-3 w-3" />
              Server Setup Needed
            </span>
          )
        }
      >
        <div className="flex flex-col gap-4">
          {/* Enable + Connection Status */}
          <div className="flex flex-wrap items-center justify-between gap-3">
            <Toggle
              checked={s.team_sync_enabled}
              label="Enable Team Tracking"
              onChange={async (checked) => {
                let code = roomDraft.trim();
                if (checked && !code) {
                  code = await api.generateTeamPin();
                  setRoomDraft(code);
                }
                await persistTeam({ enabled: checked, room_code: code });
              }}
            />

            <div className="inline-flex items-center gap-2 rounded-full border border-[var(--border-subtle)] bg-[var(--bg-app)] px-2.5 py-1 text-xs">
              <span
                className={`h-2 w-2 rounded-full ${
                  team.status_kind === "connected"
                    ? "bg-emerald-400"
                    : team.status_kind === "error"
                    ? "bg-red-500"
                    : "bg-zinc-500"
                }`}
              />
              <span className="font-medium text-[var(--text-secondary)]">
                {team.status_label}
              </span>
            </div>
          </div>

          {/* 4-Digit Channel Code Row */}
          <div className="flex flex-wrap items-center gap-2 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-app)]/60 p-3">
            <span className="text-xs font-medium text-[var(--text-secondary)] mr-1">
              Channel Code
            </span>
            <TextInput
              value={roomDraft}
              maxLength={4}
              placeholder="4829"
              onChange={(e) => {
                const digits = e.target.value.replace(/\D/g, "").slice(0, 4);
                setRoomDraft(digits);
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter" && pinValid) {
                  persistTeam({
                    enabled: true,
                    room_code: roomDraft,
                    status_msg: `Connected to Team Channel ${roomDraft}.`,
                  });
                }
              }}
              className="w-24 h-8 text-center font-mono-tabular text-base font-bold tracking-[0.22em]"
            />

            <Button
              variant="secondary"
              onClick={async () => {
                const pin = await api.generateTeamPin();
                setRoomDraft(pin);
                await persistTeam({
                  enabled: true,
                  room_code: pin,
                  status_msg: `Switched to Team Channel ${pin} — share this 4-digit code with your squad.`,
                });
              }}
              title="Generate a random 4-digit channel code"
            >
              <Dices className="h-3.5 w-3.5" />
              Random
            </Button>

            <Button
              variant="secondary"
              disabled={!pinValid}
              onClick={() =>
                api.copyToClipboard(
                  roomDraft.trim(),
                  `Copied Channel Code ${roomDraft.trim()} to clipboard.`
                )
              }
            >
              <Copy className="h-3.5 w-3.5" />
              Copy
            </Button>

            <Button
              variant={channelDirty || !s.team_sync_enabled ? "primary" : "secondary"}
              disabled={!pinValid}
              onClick={() =>
                persistTeam({
                  enabled: true,
                  room_code: roomDraft,
                  status_msg: `Connected to Team Channel ${roomDraft}.`,
                })
              }
            >
              <Radio className="h-3.5 w-3.5" />
              {!s.team_sync_enabled
                ? "Join Channel"
                : channelDirty
                ? "Switch Channel"
                : "Active Channel"}
            </Button>

            {roomDraft.length > 0 && !pinValid && (
              <span className="text-[11px] text-red-500">
                Enter all 4 digits (0000–9999)
              </span>
            )}
          </div>

          {/* Callsign + Trail Color + Minimap Preview */}
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap items-center gap-2.5">
              <span className="text-xs text-[var(--text-muted)]">Callsign</span>
              <TextInput
                value={callsignDraft}
                maxLength={28}
                placeholder="Your Star Citizen handle…"
                className="w-48"
                onChange={(e) => setCallsignDraft(e.target.value)}
                onBlur={() => {
                  if (s.team_callsign !== callsignDraft.trim()) {
                    persistTeam({ callsign: callsignDraft });
                  }
                }}
                onKeyDown={(e) => {
                  if (e.key === "Enter") persistTeam({ callsign: callsignDraft });
                }}
              />

              <span className="text-xs text-[var(--text-muted)] ml-1">
                Trail Color
              </span>
              <ColorPicker
                value={s.team_color}
                isDark={isDark}
                onChange={(col) => col && persistTeam({ color: col })}
              />
            </div>

            <Button
              variant="secondary"
              size="xs"
              onClick={() => api.showTestOverlay("Breadcrumbs")}
            >
              <Eye className="h-3 w-3" />
              Preview Team Minimap (15s)
            </Button>
          </div>
        </div>
      </SectionCard>

      {/* 2. Connected Pilots on Channel */}
      <SectionCard
        title="Pilots on This Channel"
        right={
          <span className="font-mono-tabular text-[11px] text-[var(--text-muted)]">
            {team.members.length} online
          </span>
        }
      >
        {team.members.length === 0 ? (
          <div className="flex items-center gap-2.5 text-xs text-[var(--text-muted)] py-2">
            <Users className="h-4 w-4 shrink-0 opacity-60" />
            <span>
              No active pilots on this channel yet. Teammates appear here live as they fly with{" "}
              <code className="font-mono-tabular">r_DisplayInfo 2/3</code> or{" "}
              <code className="font-mono-tabular">/showlocation</code>.
            </span>
          </div>
        ) : (
          <div className="divide-y divide-[var(--border-subtle)] -mx-4 -my-4">
            {team.members.map((m) => {
              const hex = colorHex(m.color, isDark);
              return (
                <div
                  key={m.member_id}
                  className="flex items-center justify-between px-4 py-2 text-xs"
                >
                  <div className="flex items-center gap-2">
                    <span
                      className="h-2.5 w-2.5 rounded-full shrink-0"
                      style={{ backgroundColor: hex }}
                    />
                    <span className="font-semibold" style={{ color: hex }}>
                      {m.is_me ? `${m.name} (You)` : m.name}
                    </span>
                  </div>
                  <span className="font-mono-tabular text-[11px] text-[var(--text-muted)]">
                    {m.points_count} breadcrumbs • seen {m.age_formatted}
                  </span>
                </div>
              );
            })}
          </div>
        )}
      </SectionCard>

      {/* 3. Alert & Trail Preferences */}
      <SectionCard title="Alert & Trail Preferences">
        <div className="flex flex-col gap-3">
          <Toggle
            checked={s.team_warn_on_overlap}
            label="Warn when flying into a teammate's swept area (VISITED BY <Callsign>)"
            onChange={(checked) => persistTeam({ warn_on_overlap: checked })}
          />
          <Toggle
            checked={s.team_auto_pin_high_priority}
            label="Auto-show incoming High-Priority team POIs on my screen (dismissible)"
            onChange={(checked) => persistTeam({ auto_pin_high_priority: checked })}
          />
          <div className="flex flex-wrap items-center gap-3 pt-1">
            <span className="text-xs text-[var(--text-secondary)]">
              Breadcrumb Expiration
            </span>
            <input
              type="range"
              min={1}
              max={48}
              value={s.team_breadcrumb_ttl_hours}
              onChange={(e) =>
                persistTeam({ breadcrumb_ttl_hours: Number(e.target.value) })
              }
              className="w-40"
            />
            <span className="font-mono-tabular text-xs font-medium text-[var(--text-primary)] w-12">
              {s.team_breadcrumb_ttl_hours} hrs
            </span>
            <span className="text-[11px] text-[var(--text-muted)]">
              Auto-prunes to 200 latest pts/pilot for $0/mo Spark free tier
            </span>
          </div>
        </div>
      </SectionCard>

      {/* 4. Collapsible Advanced Firebase Server Override */}
      <div className="rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-surface)]">
        <button
          type="button"
          onClick={() => setAdvancedOpen((o) => !o)}
          className="flex w-full items-center justify-between px-4 py-2.5 text-left cursor-pointer hover:bg-[var(--bg-hover)]/40 transition-colors"
        >
          <span className="inline-flex items-center gap-2 text-[11px] font-semibold uppercase tracking-wider text-[var(--text-secondary)]">
            {advancedOpen ? (
              <ChevronDown className="h-3.5 w-3.5" />
            ) : (
              <ChevronRight className="h-3.5 w-3.5" />
            )}
            {team.has_builtin_server
              ? "Advanced: Custom Firebase Server Override (Optional)"
              : "Firebase Server Setup (Required Without firebase.local.env)"}
          </span>
        </button>

        {advancedOpen && (
          <div className="border-t border-[var(--border-subtle)] p-4 flex flex-col gap-3">
            <p className="text-[11px] text-[var(--text-muted)] leading-relaxed">
              {team.has_builtin_server
                ? "This build already includes built-in Firebase server settings. Leave these fields blank to use the built-in server, or enter your own Firebase Realtime Database URL to override it."
                : "This build was compiled without a local firebase.local.env file. Paste your Firebase Realtime Database URL below (or copy firebase.local.env.example to firebase.local.env before compiling). See FIREBASE_TEAM_SYNC.md."}
            </p>

            <div className="grid grid-cols-1 md:grid-cols-[150px_1fr] items-center gap-2.5">
              <label className="text-xs text-[var(--text-secondary)]">
                Firebase RTDB URL
              </label>
              <div className="flex items-center gap-2">
                <TextInput
                  value={urlDraft}
                  onChange={(e) => setUrlDraft(e.target.value)}
                  placeholder={
                    team.has_builtin_server
                      ? "(Using built-in server — paste https:// URL to override)"
                      : "https://your-project-default-rtdb.firebaseio.com"
                  }
                  className="flex-1 font-mono-tabular"
                />
                {urlInvalid && (
                  <span className="text-[11px] text-red-500 shrink-0">
                    Must start with https://
                  </span>
                )}
              </div>

              <label className="text-xs text-[var(--text-secondary)]">
                Web API Key (Optional)
              </label>
              <TextInput
                type="password"
                value={apiKeyDraft}
                onChange={(e) => setApiKeyDraft(e.target.value)}
                placeholder="Optional — enables Firebase Anonymous Auth automatically"
                className="font-mono-tabular"
              />
            </div>

            <div className="flex flex-wrap items-center gap-2 pt-1">
              <Button
                variant="secondary"
                disabled={urlInvalid}
                onClick={() =>
                  persistTeam({
                    firebase_url: urlDraft,
                    firebase_api_key: apiKeyDraft,
                    status_msg: "Saved Firebase server settings.",
                  })
                }
              >
                <Save className="h-3.5 w-3.5" />
                Save Server Settings
              </Button>

              <Button
                variant="secondary"
                disabled={snapshot.team_test_in_progress || urlInvalid}
                onClick={async () => {
                  await api.testTeamConnection(
                    urlDraft,
                    apiKeyDraft,
                    roomDraft,
                    callsignDraft
                  );
                  onRefresh();
                }}
              >
                <Plug className="h-3.5 w-3.5" />
                {snapshot.team_test_in_progress ? "Testing…" : "Test Connection"}
              </Button>

              {team.has_custom_server && team.has_builtin_server && (
                <Button
                  size="xs"
                  variant="ghost"
                  onClick={() => {
                    setUrlDraft("");
                    setApiKeyDraft("");
                    persistTeam({
                      firebase_url: "",
                      firebase_api_key: "",
                      status_msg: "Reverted to built-in Firebase server.",
                    });
                  }}
                >
                  <RotateCcw className="h-3 w-3" />
                  Reset to Built-In
                </Button>
              )}

              <div className="flex-1" />

              <Button
                size="xs"
                variant="ghost"
                onClick={() => api.copyFirebaseRules("anon_auth")}
              >
                <ShieldCheck className="h-3 w-3" />
                Copy Rules (Anon Auth)
              </Button>
              <Button
                size="xs"
                variant="ghost"
                onClick={() => api.copyFirebaseRules("room_code_only")}
              >
                <Copy className="h-3 w-3" />
                Copy Rules (No API Key)
              </Button>
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
