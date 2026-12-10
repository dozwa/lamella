import React, { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";

import { api, ReviewDetail, SharedStatus, SyncReport } from "./api";
import { formatDateTime, t, tn } from "./i18n";
import { forgetProjectSettings } from "./settings";
import { Banner, Group, Icon, Pill, Row, Working } from "./ui";

type Run = (action: () => Promise<string | void>, done?: string) => Promise<void>;

/** Ein Satz zum Ergebnis eines Abgleichs. */
export function syncSummary(report: SyncReport): string {
  const accepted = report.received.reduce((sum, r) => sum + r.report.accepted, 0);
  const rejected = report.received.reduce((sum, r) => sum + r.report.rejected.length, 0);
  const late = report.received.reduce((sum, r) => sum + (r.report.late ?? []).reduce((n, l) => n + l.n_records, 0), 0);
  const parts = [
    report.received.length
      ? t("{files} eingelesen ({events})", {
          files: tn("{n} Datei", "{n} Dateien", report.received.length),
          events: tn("{n} neues Ereignis", "{n} neue Ereignisse", accepted),
        })
      : t("nichts Neues im Ordner"),
    report.written.length ? t("{files} abgelegt", { files: tn("{n} Datei", "{n} Dateien", report.written.length) }) : t("nichts abzulegen"),
  ];
  if (rejected) parts.push(t("{n} abgewiesen", { n: rejected }));
  if (late) parts.push(tn("{n} eigener Eintrag kam nach dem Schließen an", "{n} eigene Einträge kamen nach dem Schließen an", late));
  if (report.unreadable.length) parts.push(t("{n} noch nicht lesbar", { n: report.unreadable.length }));
  return t("Abgeglichen: {details}.", { details: parts.join(", ") });
}

const running = new Map<string, Promise<SyncReport | null>>();

/**
 * Gleicht ab, wenn ein erreichbarer Ordner verknüpft ist; sonst geschieht nichts. Wer fragt, während ein
 * Abgleich desselben Reviews läuft, bekommt dessen Ergebnis: So geht keines verloren, wenn die Seite zweimal
 * kurz nacheinander öffnet.
 */
export function syncIfLinked(reviewId: string): Promise<SyncReport | null> {
  const before = running.get(reviewId);
  if (before) return before;
  const now = api
    .sharedStatus(reviewId)
    .then((status) => (status.folder && status.reachable ? api.sharedSync(reviewId) : null))
    .finally(() => running.delete(reviewId));
  running.set(reviewId, now);
  return now;
}

/**
 * Meldung nach einer Aktion der Leitung, die andere betrifft (Runde öffnen, entblinden, schließen, Formular).
 * Mit verknüpftem Ordner gleicht die App gleich ab, statt ans Paket zu erinnern; ohne weitere Mitglieder gibt es
 * niemanden, dem ein Paket fehlte. `members`: Zahl der Mitglieder einschließlich der eigenen Person, falls bekannt.
 */
export async function distribute(reviewId: string, done: string, members?: number): Promise<string> {
  const report = await syncIfLinked(reviewId).catch(() => null);
  if (report) return t("{done} Im gemeinsamen Ordner abgelegt; die Mitglieder bekommen es mit ihrem nächsten Abgleich.", { done });
  if (members !== undefined && members <= 1) return done;
  return t("{done} Schick den Mitgliedern unter „Austausch“ ein neues Paket.", { done });
}

/** Gemeinsamer Ordner im Bereich „Austausch“: verknüpfen, abgleichen und sehen, was der letzte Abgleich tat. */
export function SharedFolderGroup({ review, run, report, onReport }: {
  review: ReviewDetail;
  run: Run;
  /** Ergebnis des letzten Abgleichs in dieser Sitzung, auch dessen beim Öffnen des Reviews. */
  report: SyncReport | null;
  onReport: (report: SyncReport | null) => void;
}) {
  const [status, setStatus] = useState<SharedStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const refresh = () => api.sharedStatus(review.id).then(setStatus).catch(() => setStatus(null));
  useEffect(() => void refresh(), [review.id, report]);

  async function sync() {
    setBusy(true);
    await run(async () => {
      const result = await api.sharedSync(review.id);
      onReport(result);
      return syncSummary(result);
    });
    setBusy(false);
    refresh();
  }

  async function link(path: string | null) {
    await run(async () => {
      await api.setSharedFolder(review.id, path);
      forgetProjectSettings(review.id);
      onReport(null);
      return path ? t("Ordner verknüpft. Mit „Abgleichen“ legst du deinen Stand dort ab.") : t("Verknüpfung gelöst. Die Dateien im Ordner bleiben liegen.");
    });
    refresh();
  }

  async function choose() {
    const path = await open({ multiple: false, directory: true, title: t("Gemeinsamer Ordner des Teams"), defaultPath: status?.folder || undefined });
    if (typeof path === "string") await link(path);
  }

  const linked = !!status?.folder;
  return (
    <Group
      title={t("Gemeinsamer Ordner")}
      footer={t("Optional: ein Ordner, den das ganze Team über einen Sync-Dienst oder ein Laufwerk teilt. Die App legt dort Pakete und Rückmeldungen ab und liest sie ein. Jede Datei ist für genau eine Person verschlüsselt; die Verblindung bleibt gewahrt.")}
        more={t("Wo der Ordner liegt, gilt nur für diesen Rechner. Die Review-Datei selbst gehört nicht hinein.")}
      action={
        <span className="ft-actions">
          {linked && (busy ? <Working>{t("Gleicht ab …")}</Working> : <button className="small primary" disabled={busy || !status?.reachable} onClick={sync}><Icon name="inbox" size={13} /> {t("Abgleichen")}</button>)}
          <button className="small" disabled={busy} onClick={choose}>{linked ? t("Anderen Ordner wählen") : t("Ordner wählen")}</button>
          {linked && <button className="small" disabled={busy} onClick={() => link(null)}>{t("Lösen")}</button>}
        </span>
      }
    >
      <p className="ft-folder">
        {linked
          ? <><Icon name="file" size={14} /> <code>{status?.folder}</code> {!status?.reachable && <Pill tone="red">{t("nicht erreichbar")}</Pill>}</>
          : <span className="muted">{t("Auf diesem Rechner ist kein Ordner verknüpft. Pakete und Rückmeldungen gehen von Hand weiter, wie unten.")}</span>}
      </p>
      {/* Abweisungen und zu spät angekommene Arbeit bleiben stehen, bis jemand sie gesehen hat; ein Abgleich
          im Hintergrund verschluckt sie so nicht. */}
      {linked && (status?.notes.length ?? 0) > 0 && (
        <Banner kind="warning">
          <ul className="sync-notes">
            {status!.notes.map((note) => (
              <li key={note.at + note.text}>{note.text}</li>
            ))}
          </ul>
          <button className="small" onClick={() => api.acknowledgeSharedNotes(review.id).then(refresh)}>{t("Gesehen")}</button>
        </Banner>
      )}
      {linked && (
        <Row>
          <span className="muted">
            {status?.last_sync ? t("Zuletzt abgeglichen: {when}", { when: formatDateTime(status.last_sync) }) : t("Noch nicht abgeglichen.")}
            {" "}{t("Beim Öffnen des Reviews gleicht die App von selbst ab.")}
          </span>
        </Row>
      )}
      {report && linked && (
        <>
          {report.received.map((r) => (
            <Row key={`in-${r.actor_id}-${r.kind}`}>
              <span className="sync-line">
                <Icon name="download" size={13} /> {r.kind === "package" ? t("Paket von {name}", { name: r.name }) : t("Rückmeldung von {name}", { name: r.name })}
                <small>
                  {tn("{n} neues Ereignis", "{n} neue Ereignisse", r.report.accepted)}
                  {r.report.records_added > 0 && <>, {tn("{n} neuer Eintrag", "{n} neue Einträge", r.report.records_added)}</>}
                  {r.report.rejected.length > 0 && <>, {t("Abgewiesen: {list}", { list: r.report.rejected.join(", ") })}</>}
                  {(r.report.late ?? []).length > 0 && <>, {tn("{n} eigener Eintrag kam nach dem Schließen an", "{n} eigene Einträge kamen nach dem Schließen an", r.report.late.reduce((n, l) => n + l.n_records, 0))}</>}
                </small>
              </span>
            </Row>
          ))}
          {report.written.map((w) => (
            <Row key={`out-${w.actor_id}-${w.kind}`}>
              <span className="sync-line">
                <Icon name="upload" size={13} /> {w.kind === "package" ? t("Paket für {name} abgelegt", { name: w.name }) : t("Rückmeldung für {name} abgelegt", { name: w.name })}
                <small>{tn("{n} Ereignis", "{n} Ereignisse", w.events)}</small>
              </span>
            </Row>
          ))}
          {report.unreadable.map((u) => (
            <Row key={`bad-${u.file}`}>
              <span className="sync-line">
                <Pill tone="red">{t("noch nicht lesbar")}</Pill> {t("Datei von {name}", { name: u.name })}
                <small>{u.reason} {t("Sie wird beim nächsten Abgleich wieder versucht.")}</small>
              </span>
            </Row>
          ))}
          {report.received.length + report.written.length + report.unreadable.length === 0 && (
            <Row><span className="muted">{t("Der Ordner und dein Stand stimmen überein.")}</span></Row>
          )}
        </>
      )}
    </Group>
  );
}
