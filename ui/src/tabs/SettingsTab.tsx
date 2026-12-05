import React, { useEffect, useState } from "react";
import {
  Activity,
  Clock,
  Download,
  Eye,
  FileCode2,
  FolderOpen,
  RefreshCw,
  RotateCcw,
  Save,
  Trash2,
  Upload,
} from "lucide-react";
import { api } from "../api";
import type {
  AppSettings,
  AppSnapshotDto,
  CaptureMethod,
  DarkMode,
  ImportMode,
  OrgDisplay,
  ShowLocationMode,
} from "../types";
import {
  Button,
  HotkeyRecorder,
  SectionCard,
  Select,
  TextInput,
  Toggle,
} from "../components/ui";

interface SettingsTabProps {
  snapshot: AppSnapshotDto;
  onRefresh: () => void;
}

const HOTKEY_DEFS: {
  field: keyof AppSettings;
  label: string;
  defaultValue: string;
}[] = [
  {
    field: "hotkey_toggle_overlay",
    label: "Toggle Overlay On/Off",
    defaultValue: "Shift+F12",
  },
  {
    field: "hotkey_toggle_players_orgs",
    label: "Toggle Players & Orgs (CPU Saver)",
    defaultValue: "Shift+F11",
  },
  {
    field: "hotkey_timed_overlay",
    label: "Timed Peek (when disabled)",
    defaultValue: "Tab",
  },
  {
    field: "hotkey_interactive_overlay",
    label: "Interactive Citizen Dossier",
    defaultValue: "Shift+0",
  },
  {
    field: "hotkey_save_waypoint",
    label: "Save POI / Waypoint Beacon",
    defaultValue: "Alt+Shift+P",
  },
  {
    field: "hotkey_broadcast_poi",
    label: "Broadcast Team POI Form",
    defaultValue: "Alt+Shift+B",
  },
  {
    field: "hotkey_showlocation",
    label: "Capture /showlocation Coords",
    defaultValue: "Alt+Shift+L",
  },
  {
    field: "hotkey_radar_zoom_in",
    label: "Breadcrumb Radar Zoom In",
    defaultValue: "Alt+Shift+[",
  },
  {
    field: "hotkey_radar_zoom_out",
    label: "Breadcrumb Radar Zoom Out",
    defaultValue: "Alt+Shift+]",
  },
];

export const SettingsTab: React.FC<SettingsTabProps> = ({ snapshot, onRefresh }) => {
  const s = snapshot.settings;
  const isLinux = snapshot.platform === "linux";
  const diag = snapshot.diagnostics;

  const [hostedUrlDraft, setHostedUrlDraft] = useState(s.hosted_config_url);

  useEffect(() => {
    setHostedUrlDraft(s.hosted_config_url);
  }, [s.hosted_config_url]);

  const patchSettings = async (
    patch: Partial<AppSettings>,
    resetCapture = false
  ) => {
    await api.updateSettings({ ...s, ...patch }, resetCapture);
    onRefresh();
  };

  return (
    <div className="flex flex-col gap-3 h-full min-h-0 overflow-y-auto pr-0.5 pb-4">
      {/* 1. Hotkeys & Timed Overlay Peek */}
      <SectionCard
        title="Hotkeys & Timed Overlay Peek"
        subtitle="Click any keycap to record a new shortcut (Esc cancels)"
      >
        <div className="divide-y divide-[var(--border-subtle)] -mx-4 -mt-4 mb-3">
          {HOTKEY_DEFS.map(({ field, label, defaultValue }) => {
            const currentVal = String(s[field]);
            return (
              <div
                key={field}
                className="flex items-center justify-between gap-3 px-4 py-2 text-xs hover:bg-[var(--bg-hover)]/35 transition-colors"
              >
                <span className="text-[var(--text-primary)]">{label}</span>
                <div className="flex items-center gap-2 shrink-0">
                  <HotkeyRecorder
                    value={currentVal}
                    onRecord={async (chord) => {
                      await api.setHotkey(field, chord);
                      onRefresh();
                    }}
                  />
                  <Button
                    size="xs"
                    variant="ghost"
                    disabled={currentVal === defaultValue}
                    title={`Reset to ${defaultValue}`}
                    onClick={async () => {
                      await api.setHotkey(field, defaultValue);
                      onRefresh();
                    }}
                  >
                    <RotateCcw className="h-3 w-3" />
                  </Button>
                </div>
              </div>
            );
          })}
        </div>

        <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
          <div className="flex items-center gap-3">
            <span className="text-xs text-[var(--text-secondary)]">
              Timed Peek Duration
            </span>
            <input
              type="range"
              min={5}
              max={30}
              value={s.timed_overlay_seconds}
              onChange={(e) =>
                patchSettings({ timed_overlay_seconds: Number(e.target.value) })
              }
              className="w-36"
            />
            <span className="font-mono-tabular text-xs font-medium w-10">
              {s.timed_overlay_seconds}s
            </span>
          </div>
          <Button
            size="xs"
            variant="secondary"
            onClick={() => api.triggerTimedPeek()}
          >
            <Clock className="h-3 w-3" />
            Trigger Peek
          </Button>
        </div>
      </SectionCard>

      {/* 2. Shareable Social Config & Cloud Sync */}
      <SectionCard
        title="Shareable Social Config & Cloud Sync"
        subtitle="100% IRIS-compatible social-config.txt import, export, and 24h hosted URL sync"
      >
        <div className="flex flex-col gap-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <Button
                variant="secondary"
                onClick={async () => {
                  await api.importSocialConfigDialog();
                  onRefresh();
                }}
              >
                <Download className="h-3.5 w-3.5" />
                Import social-config…
              </Button>
              <Button
                variant="secondary"
                onClick={async () => {
                  await api.exportSocialConfigDialog();
                  onRefresh();
                }}
              >
                <Upload className="h-3.5 w-3.5" />
                Export social-config…
              </Button>
            </div>

            <div className="flex items-center gap-2">
              <span className="text-xs text-[var(--text-muted)]">Sync Mode</span>
              <Select
                value={s.import_mode}
                onChange={(e) =>
                  patchSettings({ import_mode: e.target.value as ImportMode })
                }
              >
                <option value="Merge">Merge (Keep Local Colors)</option>
                <option value="MergeImportedWins">
                  Merge (Imported Colors Win)
                </option>
                <option value="BackupExisting">Replace (Backup Existing)</option>
              </Select>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <span className="text-xs text-[var(--text-muted)]">
              Hosted Config URL
            </span>
            <TextInput
              value={hostedUrlDraft}
              onChange={(e) => setHostedUrlDraft(e.target.value)}
              placeholder="https://github.com/… or https://pastebin.com/…"
              className="flex-1 min-w-[240px] font-mono-tabular"
            />
            <Button
              variant="secondary"
              onClick={async () => {
                try {
                  await api.saveHostedConfigUrl(hostedUrlDraft);
                } finally {
                  onRefresh();
                }
              }}
            >
              <Save className="h-3.5 w-3.5" />
              Save URL
            </Button>
            <Button
              variant="secondary"
              disabled={snapshot.sync_in_progress}
              onClick={async () => {
                await api.syncHostedConfigNow(hostedUrlDraft);
                onRefresh();
              }}
            >
              <RefreshCw
                className={`h-3.5 w-3.5 ${
                  snapshot.sync_in_progress ? "animate-spin" : ""
                }`}
              />
              {snapshot.sync_in_progress ? "Syncing…" : "Sync Now"}
            </Button>
          </div>

          <Toggle
            checked={s.hosted_config_auto_check}
            label="Automatically check Hosted Config URL once every 24 hours"
            onChange={async (checked) => {
              if (checked && !s.hosted_config_url.trim()) {
                try {
                  await api.saveHostedConfigUrl(hostedUrlDraft);
                } catch {
                  onRefresh();
                  return;
                }
              }
              await patchSettings({ hosted_config_auto_check: checked });
            }}
          />
        </div>
      </SectionCard>

      {/* 3. Players & Orgs CPU Saver */}
      <SectionCard title="Players & Orgs Overlay (Nameplates & Side Panel)">
        <Toggle
          checked={s.players_orgs_enabled}
          label="Enable Players & Orgs Nameplate Scanner & Overlay"
          description="Runs real-time nameplate OCR, sub-pixel tracking, RSI lookups, brackets, and the right-side panel. Disable to save CPU cycles when you only want Mining, Breadcrumbs, or Waypoints."
          onChange={(checked) => patchSettings({ players_orgs_enabled: checked })}
        />
      </SectionCard>

      {/* 4. Screen Capture & Performance */}
      <SectionCard title="Screen Capture & Tracking Performance">
        <div className="flex flex-col gap-3.5">
          <div className="flex flex-wrap items-center gap-3">
            <div className="flex items-center gap-2">
              <span className="text-xs text-[var(--text-muted)]">
                Capture Backend
              </span>
              <Select
                value={s.capture_method}
                onChange={(e) =>
                  patchSettings(
                    { capture_method: e.target.value as CaptureMethod },
                    true
                  )
                }
              >
                <option value="DesktopDuplication">
                  {isLinux
                    ? "PipeWire Monitor / X11 Root"
                    : "DXGI Desktop Duplication (Recommended)"}
                </option>
                <option value="WindowCapture">
                  {isLinux
                    ? "XDG Portal Window Capture"
                    : "Windows Graphics Capture (WGC)"}
                </option>
              </Select>
            </div>

            <Toggle
              checked={s.overlay_visible_in_capture}
              label="Show overlay in OBS / Window Capture"
              onChange={(checked) =>
                patchSettings({ overlay_visible_in_capture: checked })
              }
            />

            {!isLinux && (
              <Toggle
                checked={s.hide_capture_border}
                label="Hide yellow WGC capture border"
                onChange={(checked) =>
                  patchSettings({ hide_capture_border: checked }, true)
                }
              />
            )}
          </div>

          {isLinux && (
            <div className="flex items-center justify-between gap-2 rounded-md border border-[var(--border-subtle)] bg-[var(--bg-app)]/60 px-3 py-2 text-xs">
              <span className="text-[var(--text-secondary)]">
                Wayland XDG ScreenCast Token:{" "}
                <strong className="text-[var(--text-primary)]">
                  {s.linux_portal_restore_token
                    ? "Saved (no repeat prompt)"
                    : "Not yet granted"}
                </strong>
              </span>
              {s.linux_portal_restore_token && (
                <Button
                  size="xs"
                  variant="secondary"
                  onClick={() =>
                    patchSettings({ linux_portal_restore_token: "" }, true)
                  }
                >
                  Reset Portal Token
                </Button>
              )}
            </div>
          )}

          <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
            <div className="flex items-center justify-between gap-3">
              <span className="text-xs text-[var(--text-secondary)]">
                Tracking FPS Cap
              </span>
              <div className="flex items-center gap-2.5">
                <input
                  type="range"
                  min={30}
                  max={95}
                  step={5}
                  value={s.nameplate_tracking_fps}
                  onChange={(e) =>
                    patchSettings({
                      nameplate_tracking_fps: Number(e.target.value),
                    })
                  }
                  className="w-32"
                />
                <span className="font-mono-tabular text-xs font-medium w-14 text-right">
                  {s.nameplate_tracking_fps > 90
                    ? "Max"
                    : `${s.nameplate_tracking_fps} FPS`}
                </span>
              </div>
            </div>

            <div className="flex items-center justify-between gap-3">
              <span className="text-xs text-[var(--text-secondary)]">
                Tracking Loss Display
              </span>
              <div className="flex items-center gap-2.5">
                <input
                  type="range"
                  min={5}
                  max={30}
                  step={5}
                  value={s.tracking_loss_display_seconds}
                  onChange={(e) =>
                    patchSettings({
                      tracking_loss_display_seconds: Number(e.target.value),
                    })
                  }
                  className="w-32"
                />
                <span className="font-mono-tabular text-xs font-medium w-14 text-right">
                  {s.tracking_loss_display_seconds}s
                </span>
              </div>
            </div>
          </div>
        </div>
      </SectionCard>

      {/* 5. Overlay Debug HUD & Live Diagnostics */}
      <SectionCard
        title="Overlay Debug HUD & Live Diagnostics"
        right={
          <Button
            size="xs"
            variant="secondary"
            onClick={() => api.showTestOverlay("DebugHud")}
          >
            <Eye className="h-3 w-3" />
            Preview Debug HUD (15s)
          </Button>
        }
      >
        <div className="flex flex-col gap-3">
          <div className="flex flex-wrap items-center gap-5">
            <Toggle
              checked={s.debug_overlay_enabled}
              label="Show Debug / Heartbeat HUD on Overlay"
              onChange={(checked) =>
                patchSettings({ debug_overlay_enabled: checked })
              }
            />
            <Toggle
              checked={s.debug_show_candidates}
              disabled={!s.debug_overlay_enabled}
              label="Outline raw candidate boxes & scan boundary"
              onChange={(checked) =>
                patchSettings({ debug_show_candidates: checked })
              }
            />
          </div>

          {/* Crisp Telemetry Grid */}
          <div className="rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-app)] p-3 flex flex-col gap-2.5">
            <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
              <div className="flex items-center gap-2">
                <Activity className="h-3.5 w-3.5 text-cyan-500" />
                <span className="text-[var(--text-muted)]">Pipeline:</span>
                <span
                  className={`font-semibold ${
                    diag.blank_frame || diag.capture_errors > 0
                      ? "text-amber-500"
                      : "text-cyan-500"
                  }`}
                >
                  {diag.active_status || "Initializing…"}
                </span>
              </div>
              <span className="font-mono-tabular text-[11px] text-[var(--text-muted)]">
                Overlay: {diag.overlay_visible ? "Shown" : "Hidden"} • Tick #
                {diag.coordinator_ticks}
              </span>
            </div>

            <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
              <div className="rounded-md border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-2.5 py-1.5">
                <div className="text-[10px] uppercase tracking-wider text-[var(--text-muted)]">
                  Loop / Capture
                </div>
                <div className="font-mono-tabular text-xs font-semibold mt-0.5">
                  {diag.loop_hz.toFixed(0)} Hz / {diag.capture_fps.toFixed(0)} FPS
                </div>
              </div>
              <div className="rounded-md border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-2.5 py-1.5">
                <div className="text-[10px] uppercase tracking-wider text-[var(--text-muted)]">
                  Scan Latency
                </div>
                <div className="font-mono-tabular text-xs font-semibold mt-0.5">
                  {diag.last_scan_ms.toFixed(1)} ms
                </div>
              </div>
              <div className="rounded-md border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-2.5 py-1.5">
                <div className="text-[10px] uppercase tracking-wider text-[var(--text-muted)]">
                  Tracks / RSI Queue
                </div>
                <div className="font-mono-tabular text-xs font-semibold mt-0.5">
                  {diag.confirmed_tracks} conf / {diag.tentative_tracks} tent •{" "}
                  {diag.in_flight_lookups} q
                </div>
              </div>
              <div className="rounded-md border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-2.5 py-1.5">
                <div className="text-[10px] uppercase tracking-wider text-[var(--text-muted)]">
                  Detector
                </div>
                <div className="font-mono-tabular text-xs font-semibold mt-0.5">
                  {diag.candidate_boxes} box • {diag.candidate_pairs} pair •{" "}
                  {diag.ocr_reads} ocr
                </div>
              </div>
            </div>

            <div className="flex flex-wrap items-center justify-between gap-2 font-mono-tabular text-[11px] text-[var(--text-muted)]">
              <span>
                Frames: {diag.frames_captured} ({diag.capture_timeouts} idle,{" "}
                {diag.capture_errors} err)
              </span>
              <span>
                Mining: {diag.mining_status || "—"} • Last OCR:{" "}
                {diag.last_ocr_sample ?? "none"}
              </span>
            </div>

            {diag.last_capture_error && (
              <div className="font-mono-tabular text-[11px] text-red-500">
                Last Capture Error: {diag.last_capture_error}
              </div>
            )}
          </div>
        </div>
      </SectionCard>

      {/* 6. Tracking Boundary */}
      <SectionCard
        title="Tracking Boundary (% Inset from Screen Edges)"
        right={
          <Button
            size="xs"
            variant="secondary"
            onClick={() => api.showTestOverlay("Boundary")}
          >
            <Eye className="h-3 w-3" />
            Show Boundary Preview (15s)
          </Button>
        }
      >
        <div className="grid grid-cols-1 md:grid-cols-[1fr_140px] gap-4 items-center">
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            {(
              [
                ["boundary_top", "Top %"],
                ["boundary_bottom", "Bottom %"],
                ["boundary_left", "Left %"],
                ["boundary_right", "Right %"],
              ] as const
            ).map(([key, label]) => (
              <div key={key} className="flex items-center justify-between gap-2">
                <span className="text-xs text-[var(--text-secondary)]">
                  {label}
                </span>
                <div className="flex items-center gap-2">
                  <input
                    type="range"
                    min={0}
                    max={30}
                    value={s[key]}
                    onChange={(e) =>
                      patchSettings({ [key]: Number(e.target.value) })
                    }
                    className="w-28"
                  />
                  <span className="font-mono-tabular text-xs font-medium w-9 text-right">
                    {s[key]}%
                  </span>
                </div>
              </div>
            ))}
          </div>

          {/* Visual Mini-Monitor Boundary Diagram */}
          <div className="relative h-20 w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-app)] overflow-hidden">
            <div
              className="absolute border border-dashed border-cyan-500 bg-cyan-500/12 rounded-xs transition-all"
              style={{
                top: `${s.boundary_top}%`,
                bottom: `${s.boundary_bottom}%`,
                left: `${s.boundary_left}%`,
                right: `${s.boundary_right}%`,
              }}
            />
            <span className="absolute inset-0 flex items-center justify-center text-[10px] font-mono-tabular text-cyan-500/80 pointer-events-none">
              SCAN ZONE
            </span>
          </div>
        </div>
      </SectionCard>

      {/* 7. Right-Side Panel & Dossier Layout */}
      <SectionCard
        title="Right-Side Panel & Dossier Layout"
        right={
          <Button
            size="xs"
            variant="secondary"
            onClick={() => api.showTestOverlay("Panel")}
          >
            <Eye className="h-3 w-3" />
            Show Panel Preview (15s)
          </Button>
        }
      >
        <div className="flex flex-col gap-3">
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            {(
              [
                ["panel_width_percent", "Panel Width", 8, 25, "%"],
                ["panel_text_size", "Text Size", 8, 25, "px"],
                ["panel_right_gap_percent", "Right Gap", 0, 15, "%"],
                ["panel_top_gap_percent", "Top Gap", 0, 15, "%"],
                ["dossier_width_percent", "Dossier Width", 25, 45, "%"],
              ] as const
            ).map(([key, label, min, max, unit]) => (
              <div key={key} className="flex items-center justify-between gap-2">
                <span className="text-xs text-[var(--text-secondary)]">
                  {label}
                </span>
                <div className="flex items-center gap-2">
                  <input
                    type="range"
                    min={min}
                    max={max}
                    value={s[key]}
                    onChange={(e) =>
                      patchSettings({ [key]: Number(e.target.value) })
                    }
                    className="w-28"
                  />
                  <span className="font-mono-tabular text-xs font-medium w-10 text-right">
                    {s[key]}
                    {unit}
                  </span>
                </div>
              </div>
            ))}

            <div className="flex items-center justify-between gap-2">
              <span className="text-xs text-[var(--text-secondary)]">
                Org Display
              </span>
              <Select
                value={s.panel_org_display}
                onChange={(e) =>
                  patchSettings({
                    panel_org_display: e.target.value as OrgDisplay,
                  })
                }
              >
                <option value="FullName">Full Organization Name</option>
                <option value="Sid">SID Tag Only</option>
              </Select>
            </div>
          </div>

          <Toggle
            checked={s.panel_main_org_only}
            label="Show Main Org only on side panel"
            onChange={(checked) =>
              patchSettings({ panel_main_org_only: checked })
            }
          />
        </div>
      </SectionCard>

      {/* 8. Mining HUD Signal Overlay */}
      <SectionCard
        title="Mining HUD Signal Overlay"
        right={
          <Button
            size="xs"
            variant="secondary"
            onClick={() => api.openPath("mining_file")}
          >
            <FileCode2 className="h-3 w-3" />
            Edit mining.txt
          </Button>
        }
      >
        <div className="flex flex-wrap items-center justify-between gap-3">
          <Toggle
            checked={!s.mining_disabled}
            label="Enable Mining Signal Decoder (Quantainium, Bexalite, cluster counts)"
            onChange={(checked) => patchSettings({ mining_disabled: !checked })}
          />
          <div className="flex items-center gap-2.5">
            <span className="text-xs text-[var(--text-secondary)]">
              Label Zoom
            </span>
            <input
              type="range"
              min={100}
              max={200}
              step={10}
              value={s.mining_label_zoom_percent}
              onChange={(e) =>
                patchSettings({
                  mining_label_zoom_percent: Number(e.target.value),
                })
              }
              className="w-28"
            />
            <span className="font-mono-tabular text-xs font-medium w-11 text-right">
              {s.mining_label_zoom_percent}%
            </span>
          </div>
        </div>
      </SectionCard>

      {/* 9. Mining Breadcrumb Cloud */}
      <SectionCard
        title="Mining Breadcrumb Cloud (/showlocation)"
        right={
          <div className="flex items-center gap-1.5">
            <Button
              size="xs"
              variant="secondary"
              onClick={() => api.showTestOverlay("Breadcrumbs")}
            >
              <Eye className="h-3 w-3" />
              Preview Cloud (15s)
            </Button>
            <Button
              size="xs"
              variant="danger"
              disabled={snapshot.breadcrumb_count === 0}
              onClick={async () => {
                await api.clearBreadcrumbs();
                onRefresh();
              }}
            >
              <Trash2 className="h-3 w-3" />
              Clear Trail
            </Button>
          </div>
        }
      >
        <div className="flex flex-col gap-3">
          <div className="flex flex-wrap items-center gap-5">
            <Toggle
              checked={s.breadcrumbs_enabled}
              label="Enable /showlocation Breadcrumb Cloud"
              onChange={(checked) =>
                patchSettings({ breadcrumbs_enabled: checked })
              }
            />
            <Toggle
              checked={s.breadcrumbs_persist}
              disabled={!s.breadcrumbs_enabled}
              label="Persist trail across restarts"
              onChange={(checked) =>
                patchSettings({ breadcrumbs_persist: checked })
              }
            />
            <Toggle
              checked={s.breadcrumbs_screen_cloud}
              disabled={!s.breadcrumbs_enabled}
              label="Show screen color cloud in visited areas"
              onChange={(checked) =>
                patchSettings({ breadcrumbs_screen_cloud: checked })
              }
            />
          </div>

          <div className="flex flex-wrap items-center justify-between gap-3">
            <Toggle
              checked={s.breadcrumbs_auto_displayinfo}
              disabled={!s.breadcrumbs_enabled}
              label="Auto-track live position from r_DisplayInfo 2/3"
              onChange={(checked) =>
                patchSettings({ breadcrumbs_auto_displayinfo: checked })
              }
            />
            <div className="flex items-center gap-2">
              <span className="text-xs text-[var(--text-secondary)]">
                Auto-Drop Interval
              </span>
              <input
                type="range"
                min={5}
                max={120}
                disabled={
                  !s.breadcrumbs_enabled || !s.breadcrumbs_auto_displayinfo
                }
                value={s.breadcrumbs_auto_interval_secs}
                onChange={(e) =>
                  patchSettings({
                    breadcrumbs_auto_interval_secs: Number(e.target.value),
                  })
                }
                className="w-28"
              />
              <span className="font-mono-tabular text-xs font-medium w-10 text-right">
                {s.breadcrumbs_auto_interval_secs}s
              </span>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-3">
            <span className="text-xs text-[var(--text-secondary)]">
              /showlocation Hotkey ({s.hotkey_showlocation}) Mode
            </span>
            <Select
              value={s.showlocation_mode}
              onChange={(e) =>
                patchSettings({
                  showlocation_mode: e.target.value as ShowLocationMode,
                })
              }
            >
              <option value="ClipboardHelper">
                Clipboard Helper (Zero Synthetic Input — 100% EAC-Safe)
              </option>
              <option value="AutoType">
                Auto-Type in Chat (Opt-In: Enter → /showlocation)
              </option>
            </Select>

            {s.showlocation_mode === "AutoType" && (
              <Toggle
                checked={s.showlocation_toggle_f12}
                label="Toggle F12 before & after (for hidden chat)"
                onChange={(checked) =>
                  patchSettings({ showlocation_toggle_f12: checked })
                }
              />
            )}
          </div>

          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-2.5">
              <span className="text-xs text-[var(--text-secondary)]">
                Visited Cloud Radius
              </span>
              <input
                type="range"
                min={1}
                max={25}
                disabled={!s.breadcrumbs_enabled}
                value={s.breadcrumbs_visited_radius_km}
                onChange={(e) =>
                  patchSettings({
                    breadcrumbs_visited_radius_km: Number(e.target.value),
                  })
                }
                className="w-32"
              />
              <span className="font-mono-tabular text-xs font-medium w-12">
                {s.breadcrumbs_visited_radius_km} km
              </span>
            </div>
            <span className="font-mono-tabular text-[11px] text-[var(--text-muted)]">
              {snapshot.breadcrumb_count} pts • {snapshot.breadcrumb_summary}
            </span>
          </div>

          {/* Radar Window Scale Pill Selector */}
          <div className="flex flex-wrap items-center gap-1.5">
            <span className="text-xs text-[var(--text-secondary)] mr-1.5">
              Radar Scale
            </span>
            {[0, ...snapshot.vocab.radar_scales_km].map((km) => {
              const selected = s.breadcrumbs_radar_range_km === km;
              return (
                <button
                  key={km}
                  type="button"
                  disabled={!s.breadcrumbs_enabled}
                  onClick={() =>
                    patchSettings({ breadcrumbs_radar_range_km: km })
                  }
                  className={`h-6 rounded-md border px-2 text-[11px] font-mono-tabular transition-colors cursor-pointer disabled:opacity-40 ${
                    selected
                      ? "border-cyan-500/60 bg-cyan-500/15 text-cyan-500 font-semibold"
                      : "border-[var(--border-subtle)] bg-[var(--bg-app)] text-[var(--text-secondary)] hover:bg-[var(--bg-hover)]"
                  }`}
                >
                  {km === 0 ? "Auto" : `${km} km`}
                </button>
              );
            })}
          </div>
        </div>
      </SectionCard>

      {/* 10. Waypoint Beacons */}
      <SectionCard
        title="Waypoint Beacons (Custom POIs)"
        right={
          <Button
            size="xs"
            variant="secondary"
            onClick={() => api.showTestOverlay("Waypoint")}
          >
            <Eye className="h-3 w-3" />
            Preview Beacon HUD (15s)
          </Button>
        }
      >
        <div className="flex flex-wrap items-center gap-5">
          <Toggle
            checked={s.waypoints_enabled}
            label="Enable Waypoint HUD Beacons"
            onChange={(checked) =>
              patchSettings({ waypoints_enabled: checked })
            }
          />
          <Toggle
            checked={s.waypoints_show_ring_marker}
            disabled={!s.waypoints_enabled}
            label="Show floating directional HUD ring marker"
            onChange={(checked) =>
              patchSettings({ waypoints_show_ring_marker: checked })
            }
          />
        </div>
      </SectionCard>

      {/* 11. Cache, Appearance & Files */}
      <SectionCard title="Cache, Appearance & Files">
        <div className="flex flex-col gap-3.5">
          <div className="flex flex-wrap items-center gap-3">
            <div className="flex items-center gap-2">
              <span className="text-xs text-[var(--text-muted)]">
                RSI Cache TTL
              </span>
              <Select
                value={s.cache_ttl_days}
                onChange={(e) =>
                  patchSettings({ cache_ttl_days: Number(e.target.value) })
                }
              >
                <option value={30}>30 days</option>
                <option value={7}>7 days</option>
              </Select>
            </div>

            <Button
              variant="secondary"
              disabled={snapshot.refresh_in_progress}
              onClick={async () => {
                await api.refreshCacheNow();
                onRefresh();
              }}
            >
              <RefreshCw
                className={`h-3.5 w-3.5 ${
                  snapshot.refresh_in_progress ? "animate-spin" : ""
                }`}
              />
              {snapshot.refresh_in_progress
                ? "Refreshing RSI…"
                : "Refresh Cached Orgs & Players"}
            </Button>

            <div className="flex items-center gap-2 ml-auto">
              <span className="text-xs text-[var(--text-muted)]">Theme</span>
              <Select
                value={s.settings_dark_mode}
                onChange={(e) =>
                  patchSettings({
                    settings_dark_mode: e.target.value as DarkMode,
                  })
                }
              >
                <option value="System">System</option>
                <option value="On">Dark</option>
                <option value="Off">Light</option>
              </Select>

              <span className="text-xs text-[var(--text-muted)] ml-1">
                UI Scale
              </span>
              <Select
                value={s.settings_window_scale}
                onChange={(e) =>
                  patchSettings({
                    settings_window_scale: Number(e.target.value),
                  })
                }
              >
                {snapshot.vocab.window_scales.map((sc) => (
                  <option key={sc} value={sc}>
                    {sc}%
                  </option>
                ))}
              </Select>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-5">
            <Toggle
              checked={s.session_log_enabled}
              label="Enable session log file"
              onChange={(checked) =>
                patchSettings({ session_log_enabled: checked })
              }
            />
            <Toggle
              checked={s.check_for_updates}
              label="Check for updates on startup"
              onChange={(checked) =>
                patchSettings({ check_for_updates: checked })
              }
            />
          </div>

          <div className="flex flex-wrap items-center gap-2 pt-2 border-t border-[var(--border-subtle)]">
            <Button
              size="xs"
              variant="secondary"
              onClick={() => api.openPath("config_dir")}
            >
              <FolderOpen className="h-3 w-3" />
              Open Config Folder
            </Button>
            <Button
              size="xs"
              variant="secondary"
              onClick={() => api.openPath("logs_dir")}
            >
              <FolderOpen className="h-3 w-3" />
              Open Log Folder
            </Button>
            <Button
              size="xs"
              variant="secondary"
              onClick={() => api.openPath("exclusions_file")}
            >
              <FileCode2 className="h-3 w-3" />
              Edit exclusions.txt
            </Button>
            <Button
              size="xs"
              variant="secondary"
              onClick={async () => {
                await api.reloadExclusions();
                onRefresh();
              }}
            >
              <RefreshCw className="h-3 w-3" />
              Reload Exclusions
            </Button>
          </div>
        </div>
      </SectionCard>
    </div>
  );
};
