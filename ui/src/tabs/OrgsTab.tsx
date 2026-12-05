import React, { useMemo, useState } from "react";
import { Building2, ExternalLink, Plus, Search, Trash2 } from "lucide-react";
import { api } from "../api";
import type { AppSnapshotDto, OverlayColor } from "../types";
import {
  Button,
  ColorPicker,
  ColorRankStrip,
  PlayersOrgsPausedBanner,
  TextInput,
  Toggle,
  colorHex,
} from "../components/ui";

interface OrgsTabProps {
  snapshot: AppSnapshotDto;
  isDark: boolean;
  onRefresh: () => void;
}

export const OrgsTab: React.FC<OrgsTabProps> = ({ snapshot, isDark, onRefresh }) => {
  const [newSid, setNewSid] = useState("");
  const [newColor, setNewColor] = useState<OverlayColor>("Red");
  const [filter, setFilter] = useState("");

  const filtered = useMemo(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return snapshot.orgs_enriched;
    return snapshot.orgs_enriched.filter(
      (o) =>
        o.sid.toLowerCase().includes(q) ||
        (o.long_name ?? "").toLowerCase().includes(q)
    );
  }, [snapshot.orgs_enriched, filter]);

  const handleAdd = async () => {
    const sid = newSid.trim().toUpperCase();
    if (!sid) return;
    try {
      await api.addOrg(sid, newColor);
      setNewSid("");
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

      <ColorRankStrip
        activeColors={snapshot.active_org_colors}
        isDark={isDark}
        onMove={async (color, delta) => {
          await api.moveOrgColorRank(color, delta);
          onRefresh();
        }}
      />

      {/* Add & Options Bar */}
      <div className="flex flex-wrap items-center justify-between gap-2.5 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3 py-2.5">
        <div className="flex flex-wrap items-center gap-2">
          <span className="text-xs text-[var(--text-muted)]">Org SID</span>
          <TextInput
            value={newSid}
            onChange={(e) => setNewSid(e.target.value.toUpperCase())}
            onKeyDown={(e) => {
              if (e.key === "Enter") handleAdd();
            }}
            placeholder="e.g. XPLOR…"
            className="w-32 font-mono-tabular uppercase"
          />
          <ColorPicker
            value={newColor}
            onChange={(c) => c && setNewColor(c)}
            isDark={isDark}
          />
          <Button variant="primary" onClick={handleAdd}>
            <Plus className="h-3.5 w-3.5" />
            Add Org
          </Button>
          <div className="h-4 w-px bg-[var(--border-subtle)] mx-1 hidden sm:block" />
          <Toggle
            checked={snapshot.social.orgs_main_org_only}
            label="Match main org only"
            onChange={async (checked) => {
              await api.setOrgsMainOrgOnly(checked);
              onRefresh();
            }}
          />
        </div>

        <div className="relative">
          <Search className="h-3.5 w-3.5 text-[var(--text-muted)] absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
          <TextInput
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            placeholder="Filter orgs…"
            className="w-44 pl-7"
          />
        </div>
      </div>

      {/* Subheader count */}
      <div className="px-0.5 text-xs text-[var(--text-secondary)]">
        Showing <strong className="text-[var(--text-primary)]">{filtered.length}</strong> of{" "}
        <strong className="text-[var(--text-primary)]">
          {snapshot.orgs_enriched.length}
        </strong>{" "}
        listed organizations — Tier 2 priority, renders{" "}
        <code className="font-mono-tabular text-[var(--text-primary)]">[ ]</code> square brackets
      </div>

      {/* Org Rows */}
      <div className="flex-1 min-h-0 overflow-y-auto rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-surface)] divide-y divide-[var(--border-subtle)]">
        {filtered.length === 0 ? (
          <div className="flex flex-col items-center justify-center py-16 text-center px-6">
            <Building2 className="h-8 w-8 text-[var(--text-muted)] opacity-40 mb-2" />
            <p className="text-xs font-medium text-[var(--text-secondary)]">
              {snapshot.orgs_enriched.length === 0
                ? "No organizations added yet"
                : "No matching organizations"}
            </p>
            <p className="text-[11px] text-[var(--text-muted)] mt-1 max-w-sm">
              Add an organization SID above to highlight all of its members with priority-ranked
              square brackets.
            </p>
          </div>
        ) : (
          filtered.map((org) => {
            const hex = colorHex(org.color, isDark);
            const metaParts: string[] = [];
            if (org.long_name) metaParts.push(org.long_name);
            if (org.member_count != null)
              metaParts.push(`${org.member_count.toLocaleString()} members`);
            if (org.archetype) metaParts.push(org.archetype);

            return (
              <div
                key={org.sid}
                className="flex items-center justify-between gap-3 px-4 py-2.5 hover:bg-[var(--bg-hover)]/50 transition-colors"
              >
                <div className="flex items-center gap-3 min-w-0">
                  <span className="font-mono-tabular text-xs text-[var(--text-muted)] w-7 shrink-0">
                    #{org.priority}
                  </span>
                  <span
                    className="h-2.5 w-2.5 rounded-full shrink-0"
                    style={{ backgroundColor: hex }}
                  />
                  <span
                    className="text-sm font-semibold tracking-tight shrink-0"
                    style={{ color: hex }}
                  >
                    [{org.sid}]
                  </span>
                  {metaParts.length > 0 && (
                    <span className="text-xs text-[var(--text-secondary)] truncate">
                      {metaParts.join(" • ")}
                    </span>
                  )}
                </div>

                <div className="flex items-center gap-2 shrink-0">
                  <ColorPicker
                    value={org.color}
                    size="xs"
                    align="right"
                    isDark={isDark}
                    onChange={async (col) => {
                      if (!col) return;
                      await api.updateOrgColor(org.sid, col);
                      onRefresh();
                    }}
                  />
                  <Button
                    variant="ghost"
                    size="xs"
                    className="text-[var(--text-primary)]"
                    title="Open RSI Organization Page"
                    onClick={() =>
                      api.openExternalUrl(
                        `https://robertsspaceindustries.com/en/orgs/${org.sid}`
                      )
                    }
                  >
                    RSI
                    <ExternalLink className="h-3.5 w-3.5" />
                  </Button>
                  <Button
                    variant="ghost"
                    size="xs"
                    title="Remove organization"
                    className="text-[var(--text-secondary)] hover:text-red-400"
                    onClick={async () => {
                      await api.removeOrg(org.sid);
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
