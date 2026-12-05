import React, { useMemo, useState } from "react";
import { ExternalLink, FileText, Plus, Search, Trash2, Users } from "lucide-react";
import { api } from "../api";
import type { AppSnapshotDto, OverlayColor } from "../types";
import {
  Button,
  ColorPicker,
  PlayersOrgsPausedBanner,
  TextInput,
  colorHex,
} from "../components/ui";

interface PlayersTabProps {
  snapshot: AppSnapshotDto;
  isDark: boolean;
  onRefresh: () => void;
}

export const PlayersTab: React.FC<PlayersTabProps> = ({
  snapshot,
  isDark,
  onRefresh,
}) => {
  const [newHandle, setNewHandle] = useState("");
  const [newColor, setNewColor] = useState<OverlayColor>("Red");
  const [filter, setFilter] = useState("");

  const filtered = useMemo(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return snapshot.players_enriched;
    return snapshot.players_enriched.filter(
      (p) =>
        p.handle.toLowerCase().includes(q) ||
        p.main_org_text.toLowerCase().includes(q)
    );
  }, [snapshot.players_enriched, filter]);

  const handleAdd = async () => {
    const raw = newHandle.trim();
    if (!raw) return;
    try {
      await api.addPlayer(raw, newColor);
      setNewHandle("");
      onRefresh();
    } catch {
      onRefresh();
    }
  };

  return (
    <div className="flex flex-col gap-3 h-full min-h-0">
      <PlayersOrgsPausedBanner
        enabled={snapshot.settings.players_orgs_enabled}
        onResume={async () => {
          await api.togglePlayersOrgs();
          onRefresh();
        }}
      />

      {/* Add & Filter Bar */}
      <div className="flex flex-wrap items-center justify-between gap-2.5 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3.5 py-3">
        <div className="flex flex-wrap items-center gap-2.5">
          <span className="text-xs font-medium text-[var(--text-primary)]">Handle</span>
          <TextInput
            value={newHandle}
            onChange={(e) => setNewHandle(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") handleAdd();
            }}
            placeholder="Star Citizen handle…"
            className="w-56"
          />
          <ColorPicker
            value={newColor}
            onChange={(c) => c && setNewColor(c)}
            isDark={isDark}
          />
          <Button variant="primary" onClick={handleAdd}>
            <Plus className="h-4 w-4" />
            Add Player
          </Button>
        </div>

        <div className="relative">
          <Search className="h-4 w-4 text-[var(--text-muted)] absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
          <TextInput
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            placeholder="Filter players…"
            className="w-52 pl-8"
          />
        </div>
      </div>

      {/* Subheader count */}
      <div className="flex items-center justify-between px-0.5 text-xs text-[var(--text-secondary)]">
        <span>
          Showing{" "}
          <strong className="text-[var(--text-primary)]">
            {filtered.length}
          </strong>{" "}
          of{" "}
          <strong className="text-[var(--text-primary)]">
            {snapshot.players_enriched.length}
          </strong>{" "}
          listed players — Tier 1 highest priority, renders{" "}
          <code className="font-mono-tabular text-[var(--text-primary)]">
            {"{ }"}
          </code>{" "}
          curly brackets
        </span>
      </div>

      {/* Player List */}
      <div className="flex-1 min-h-0 overflow-y-auto rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-surface)] divide-y divide-[var(--border-subtle)]">
        {filtered.length === 0 ? (
          <div className="flex flex-col items-center justify-center py-16 text-center px-6">
            <Users className="h-8 w-8 text-[var(--text-muted)] opacity-40 mb-2" />
            <p className="text-xs font-medium text-[var(--text-secondary)]">
              {snapshot.players_enriched.length === 0
                ? "No players added yet"
                : "No matching players"}
            </p>
            <p className="text-[11px] text-[var(--text-muted)] mt-1 max-w-sm">
              Add individual Star Citizen handles above to override their
              bracket color regardless of organization membership.
            </p>
          </div>
        ) : (
          filtered.map((entry) => {
            const hex = colorHex(entry.color, isDark);
            return (
              <div
                key={entry.handle}
                className="flex items-center justify-between gap-3 px-4 py-2.5 hover:bg-[var(--bg-hover)]/50 transition-colors"
              >
                <div className="flex items-center gap-3 min-w-0">
                  <span
                    className="h-2.5 w-2.5 rounded-full shrink-0"
                    style={{ backgroundColor: hex }}
                  />
                  <span
                    className="text-sm font-semibold tracking-tight truncate"
                    style={{ color: hex }}
                  >
                    {`{${entry.handle}}`}
                  </span>
                  {entry.main_org_text && (
                    <span className="text-xs text-[var(--text-secondary)] truncate">
                      {entry.main_org_text}
                    </span>
                  )}
                  {entry.has_note && (
                    <span className="inline-flex items-center gap-1 rounded bg-cyan-500/15 px-2 py-0.5 text-xs font-medium text-cyan-400 shrink-0">
                      <FileText className="h-3 w-3" />
                      Note
                    </span>
                  )}
                </div>

                <div className="flex items-center gap-2 shrink-0">
                  <ColorPicker
                    value={entry.color}
                    size="xs"
                    align="right"
                    isDark={isDark}
                    onChange={async (col) => {
                      if (!col) return;
                      await api.updatePlayerColor(entry.handle, col);
                      onRefresh();
                    }}
                  />
                  <Button
                    variant="ghost"
                    size="xs"
                    className="text-[var(--text-primary)]"
                    title="Open RSI Citizen Profile"
                    onClick={() =>
                      api.openExternalUrl(
                        `https://robertsspaceindustries.com/en/citizens/${entry.handle}`
                      )
                    }
                  >
                    RSI
                    <ExternalLink className="h-3.5 w-3.5" />
                  </Button>
                  <Button
                    variant="ghost"
                    size="xs"
                    title="Remove player"
                    className="text-[var(--text-secondary)] hover:text-red-400"
                    onClick={async () => {
                      await api.removePlayer(entry.handle);
                      onRefresh();
                    }}
                  >
                    <Trash2 className="h-4 w-4" />
                  </Button>
                </div>
              </div>
            );
          })
        )}
      </div>
    </div>
  );
};
