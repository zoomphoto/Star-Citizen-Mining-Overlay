import React, { useCallback, useEffect, useState } from "react";
import {
  Activity,
  Building2,
  Compass,
  ExternalLink,
  Layers,
  Monitor,
  Moon,
  Power,
  Radio,
  ScanEye,
  Settings,
  SlidersHorizontal,
  Sun,
  Users,
  X,
} from "lucide-react";
import { api } from "./api";
import type { AppSnapshotDto, DarkMode } from "./types";
import { Button, Toggle } from "./components/ui";
import { PlayersTab } from "./tabs/PlayersTab";
import { OrgsTab } from "./tabs/OrgsTab";
import { OrgAttributesTab } from "./tabs/OrgAttributesTab";
import { WaypointsTab } from "./tabs/WaypointsTab";
import { TeamTab } from "./tabs/TeamTab";
import { SettingsTab } from "./tabs/SettingsTab";

type NavTab =
  | "players"
  | "orgs"
  | "attributes"
  | "waypoints"
  | "team"
  | "settings";

function resolveIsDark(mode: DarkMode, systemDark: boolean): boolean {
  if (mode === "On") return true;
  if (mode === "Off") return false;
  return systemDark;
}

export const SettingsApp: React.FC = () => {
  const [snapshot, setSnapshot] = useState<AppSnapshotDto | null>(null);
  const [activeTab, setActiveTab] = useState<NavTab>("players");
  const [systemDark, setSystemDark] = useState(() =>
    window.matchMedia("(prefers-color-scheme: dark)").matches
  );

  const fetchSnapshot = useCallback(async () => {
    try {
      const data = await api.getAppSnapshot();
      setSnapshot(data);
    } catch (err) {
      console.error("Failed to fetch app snapshot:", err);
    }
  }, []);

  // Listen to OS dark mode changes
  useEffect(() => {
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = (e: MediaQueryListEvent) => setSystemDark(e.matches);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);

  // Initial fetch + Tauri state-changed event + lightweight 500ms telemetry refresh only while visible
  useEffect(() => {
    fetchSnapshot();

    let unlisten: (() => void) | null = null;
    api.onStateChanged(() => fetchSnapshot()).then((fn) => {
      unlisten = fn;
    });

    const interval = window.setInterval(() => {
      if (!document.hidden) {
        fetchSnapshot();
      }
    }, 500);

    const onVisChange = () => {
      if (!document.hidden) {
        fetchSnapshot();
      }
    };
    document.addEventListener("visibilitychange", onVisChange);

    return () => {
      unlisten?.();
      window.clearInterval(interval);
      document.removeEventListener("visibilitychange", onVisChange);
    };
  }, [fetchSnapshot]);

  const isDark = snapshot
    ? resolveIsDark(snapshot.settings.settings_dark_mode, systemDark)
    : systemDark;

  // Apply theme class & UI zoom scale
  useEffect(() => {
    document.documentElement.classList.toggle("dark", isDark);
    const scale = snapshot?.settings.settings_window_scale ?? 100;
    const clamped = Math.min(175, Math.max(100, scale));
    (document.documentElement.style as CSSStyleDeclaration & { zoom?: string }).zoom =
      `${clamped}%`;
  }, [isDark, snapshot?.settings.settings_window_scale]);

  if (!snapshot) {
    return (
      <div className="flex h-full w-full items-center justify-center bg-[var(--bg-app)] text-xs text-[var(--text-muted)]">
        Loading SC Overlay…
      </div>
    );
  }

  const s = snapshot.settings;
  const game = snapshot.game_window;

  const gameStatusDot =
    game.state_kind === "active"
      ? "bg-emerald-400"
      : game.state_kind === "not_borderless"
      ? "bg-amber-400"
      : game.state_kind === "unfocused"
      ? "bg-cyan-400"
      : "bg-zinc-500";

  const gameStatusText =
    game.state_kind === "active"
      ? "text-emerald-500"
      : game.state_kind === "not_borderless"
      ? "text-amber-500"
      : game.state_kind === "unfocused"
      ? "text-cyan-500"
      : "text-[var(--text-muted)]";

  const navItems: {
    id: NavTab;
    label: string;
    icon: React.ReactNode;
    badge?: string | number;
    badgeAccent?: boolean;
  }[] = [
    {
      id: "players",
      label: "Players",
      icon: <Users className="h-3.5 w-3.5" />,
      badge: snapshot.players_enriched.length,
    },
    {
      id: "orgs",
      label: "Organizations",
      icon: <Building2 className="h-3.5 w-3.5" />,
      badge: snapshot.orgs_enriched.length,
    },
    {
      id: "attributes",
      label: "Org Attributes",
      icon: <SlidersHorizontal className="h-3.5 w-3.5" />,
      badge: snapshot.active_rule_colors.length || undefined,
    },
    {
      id: "waypoints",
      label: "POIs / Beacons",
      icon: <Compass className="h-3.5 w-3.5" />,
      badge: snapshot.waypoints.length,
      badgeAccent: snapshot.tracked_waypoint_ids.length > 0,
    },
    {
      id: "team",
      label: "Team Sync",
      icon: <Radio className="h-3.5 w-3.5" />,
      badge:
        s.team_sync_enabled && s.team_room_code
          ? `#${s.team_room_code}`
          : undefined,
      badgeAccent: snapshot.team.status_kind === "connected",
    },
    {
      id: "settings",
      label: "Settings",
      icon: <Settings className="h-3.5 w-3.5" />,
    },
  ];

  const cycleTheme = async () => {
    const next: DarkMode =
      s.settings_dark_mode === "On"
        ? "Off"
        : s.settings_dark_mode === "Off"
        ? "System"
        : "On";
    await api.updateSettings({ ...s, settings_dark_mode: next }, false);
    fetchSnapshot();
  };

  return (
    <div className="flex h-full w-full bg-[var(--bg-app)] text-[var(--text-primary)] overflow-hidden">
      {/* Left Sidebar (Linear-inspired minimal navigation) */}
      <aside className="flex w-64 shrink-0 flex-col border-r border-[var(--border-subtle)] bg-[var(--bg-sidebar)]">
        {/* Brand Header */}
        <div className="flex items-center justify-between px-4 h-14 border-b border-[var(--border-subtle)]">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="flex h-7 w-7 items-center justify-center rounded-md bg-cyan-500/15 border border-cyan-500/35 text-cyan-400 shrink-0">
              <Layers className="h-4 w-4" />
            </div>
            <div className="min-w-0">
              <div className="text-sm font-semibold tracking-tight leading-none truncate text-[var(--text-primary)]">
                SC Overlay
              </div>
              <div className="text-[11px] font-mono-tabular text-[var(--text-muted)] mt-0.5">
                v{snapshot.version}
              </div>
            </div>
          </div>

          <button
            type="button"
            title={`Theme: ${s.settings_dark_mode} (click to cycle)`}
            onClick={cycleTheme}
            className="rounded-md p-1.5 text-[var(--text-muted)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)] transition-colors cursor-pointer"
          >
            {s.settings_dark_mode === "System" ? (
              <Monitor className="h-3.5 w-3.5" />
            ) : isDark ? (
              <Moon className="h-3.5 w-3.5" />
            ) : (
              <Sun className="h-3.5 w-3.5" />
            )}
          </button>
        </div>

        {/* Navigation Links */}
        <nav className="flex-1 overflow-y-auto px-3 py-3 flex flex-col gap-1">
          {navItems.map((item) => {
            const active = activeTab === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => setActiveTab(item.id)}
                className={`flex w-full items-center justify-between gap-2 rounded-md px-3 py-2 text-sm font-medium transition-colors cursor-pointer ${
                  active
                    ? "bg-[var(--bg-hover)] text-[var(--text-primary)] shadow-2xs"
                    : "text-[var(--text-secondary)] hover:bg-[var(--bg-hover)]/65 hover:text-[var(--text-primary)]"
                }`}
              >
                <span className="flex items-center gap-2.5 min-w-0">
                  <span className={active ? "text-cyan-400" : "text-[var(--text-muted)]"}>
                    {item.icon}
                  </span>
                  <span className="truncate">{item.label}</span>
                </span>
                {item.badge !== undefined && (
                  <span
                    className={`rounded-full px-2 py-0.5 text-[11px] font-mono-tabular leading-none ${
                      item.badgeAccent
                        ? "bg-emerald-500/18 text-emerald-400 font-semibold"
                        : "bg-[var(--bg-elevated)] text-[var(--text-secondary)]"
                    }`}
                  >
                    {item.badge}
                  </span>
                )}
              </button>
            );
          })}

          <div className="my-2.5 h-px bg-[var(--border-subtle)]" />

          {/* Quick Overlay Toggles */}
          <div className="px-2 py-1 flex flex-col gap-3">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-[var(--text-muted)]">
              Live Controls
            </div>
            <div className="flex items-center justify-between gap-2">
              <span className="text-xs font-medium text-[var(--text-primary)]">
                Overlay Active
              </span>
              <Toggle
                checked={!s.overlay_disabled}
                onChange={async () => {
                  await api.toggleOverlay();
                  fetchSnapshot();
                }}
              />
            </div>
            <div className="flex items-center justify-between gap-2">
              <span className="text-xs font-medium text-[var(--text-primary)]">
                Players &amp; Orgs
              </span>
              <Toggle
                checked={s.players_orgs_enabled}
                title="Toggle live nameplate OCR & tracking (disable to save CPU)"
                onChange={async () => {
                  await api.togglePlayersOrgs();
                  fetchSnapshot();
                }}
              />
            </div>
            <div className="flex items-center justify-between gap-2">
              <span className="text-xs font-medium text-[var(--text-primary)]">
                Debug HUD
              </span>
              <Toggle
                checked={s.debug_overlay_enabled}
                title="Show live heartbeat & pipeline counters on overlay"
                onChange={async () => {
                  await api.toggleDebugHud();
                  fetchSnapshot();
                }}
              />
            </div>
          </div>
        </nav>

        {/* Sidebar Footer Actions */}
        <div className="border-t border-[var(--border-subtle)] p-3 flex flex-col gap-1.5">
          <Button
            variant="secondary"
            className="w-full justify-between"
            onClick={() => api.openInteractive(false)}
          >
            <span className="inline-flex items-center gap-2">
              <ScanEye className="h-4 w-4 text-cyan-400" />
              Interactive Dossier
            </span>
            <kbd className="rounded bg-[var(--bg-app)] px-1.5 py-0.5 text-[11px] font-mono-tabular text-[var(--text-secondary)]">
              {s.hotkey_interactive_overlay}
            </kbd>
          </Button>
          <Button
            variant="ghost"
            size="sm"
            className="w-full justify-start text-[var(--text-secondary)] hover:text-red-400"
            title="Exit SC Overlay completely (closing the window minimizes to system tray)"
            onClick={() => api.quitApp()}
          >
            <Power className="h-3.5 w-3.5" />
            Quit SC Overlay
          </Button>
        </div>
      </aside>

      {/* Main Content Area */}
      <div className="flex flex-1 flex-col min-w-0 h-full overflow-hidden">
        {/* Slim Top Status Header */}
        <header className="flex h-14 shrink-0 items-center justify-between gap-3 border-b border-[var(--border-subtle)] bg-[var(--bg-surface)] px-5">
          <div className="flex items-center gap-3 min-w-0">
            <h1 className="text-base font-semibold tracking-tight truncate text-[var(--text-primary)]">
              {navItems.find((n) => n.id === activeTab)?.label}
            </h1>
            <div className="h-4 w-px bg-[var(--border-subtle)]" />
            <div className="inline-flex items-center gap-2 text-xs min-w-0">
              <span className={`h-2.5 w-2.5 rounded-full shrink-0 ${gameStatusDot}`} />
              <span className={`truncate font-medium ${gameStatusText}`}>
                {game.state_label}
              </span>
            </div>
          </div>

          <div
            className="inline-flex items-center gap-1.5 font-mono-tabular text-xs text-[var(--text-secondary)] shrink-0"
            title="Live background coordinator heartbeat"
          >
            <Activity className="h-3.5 w-3.5 text-cyan-400" />
            <span>
              #{String(snapshot.diagnostics.coordinator_ticks % 10000).padStart(4, "0")}
            </span>
          </div>
        </header>

        {/* Banners (Update Available + Status Toast) */}
        {(snapshot.update_available || snapshot.status_banner) && (
          <div className="flex flex-col gap-1.5 px-5 pt-3 shrink-0">
            {snapshot.update_available && (
              <div className="flex items-center justify-between gap-2 rounded-lg border border-cyan-500/35 bg-cyan-500/10 px-3 py-1.5 text-xs">
                <div className="flex items-center gap-2">
                  <span className="font-semibold text-cyan-500">
                    New release {snapshot.update_available[0]} is available
                  </span>
                  <Button
                    size="xs"
                    variant="secondary"
                    onClick={() =>
                      api.openExternalUrl(snapshot.update_available![1])
                    }
                  >
                    View Release
                    <ExternalLink className="h-3 w-3" />
                  </Button>
                </div>
                <button
                  type="button"
                  onClick={async () => {
                    await api.dismissUpdateBanner();
                    fetchSnapshot();
                  }}
                  className="rounded p-0.5 text-[var(--text-muted)] hover:bg-[var(--bg-hover)] cursor-pointer"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>
            )}

            {snapshot.status_banner && (
              <div
                className={`flex items-center justify-between gap-2 rounded-lg border px-3 py-1.5 text-xs ${
                  snapshot.status_banner.is_error
                    ? "border-red-500/35 bg-red-500/10 text-red-500 dark:text-red-300"
                    : "border-cyan-500/30 bg-cyan-500/10 text-[var(--text-primary)]"
                }`}
              >
                <span className="truncate">{snapshot.status_banner.text}</span>
                <button
                  type="button"
                  onClick={async () => {
                    await api.dismissStatusBanner();
                    fetchSnapshot();
                  }}
                  className="rounded p-0.5 text-[var(--text-muted)] hover:bg-[var(--bg-hover)] cursor-pointer shrink-0"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>
            )}
          </div>
        )}

        {/* Active Tab Viewport */}
        <main className="flex-1 min-h-0 overflow-hidden px-5 py-4">
          {activeTab === "players" && (
            <PlayersTab
              snapshot={snapshot}
              isDark={isDark}
              onRefresh={fetchSnapshot}
            />
          )}
          {activeTab === "orgs" && (
            <OrgsTab
              snapshot={snapshot}
              isDark={isDark}
              onRefresh={fetchSnapshot}
            />
          )}
          {activeTab === "attributes" && (
            <OrgAttributesTab
              snapshot={snapshot}
              isDark={isDark}
              onRefresh={fetchSnapshot}
            />
          )}
          {activeTab === "waypoints" && (
            <WaypointsTab
              snapshot={snapshot}
              isDark={isDark}
              onRefresh={fetchSnapshot}
            />
          )}
          {activeTab === "team" && (
            <TeamTab
              snapshot={snapshot}
              isDark={isDark}
              onRefresh={fetchSnapshot}
            />
          )}
          {activeTab === "settings" && (
            <SettingsTab snapshot={snapshot} onRefresh={fetchSnapshot} />
          )}
        </main>
      </div>
    </div>
  );
};
