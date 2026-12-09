// Zeitstempel: der Stand des Logs, bei einem Dienst nach RFC 3161 gestempelt.
// Anfrage, Prüfung und was ein Zeitstempel deckt, rechnet der Kern; gesendet wird nur ein Hash.

import React, { useEffect, useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";

import { api, errorText, ReviewDetail, TimestampsStatus } from "./api";
import { t, tn } from "./i18n";
import { inFolder } from "./settings";
import { Banner, Group, Icon, Pill, Row, Working } from "./ui";

/** `2026-12-01T10:00:00Z` → `2026-12-01 10:00:00 UTC`. */
function utc(time: string): string {
  return `${time.replace("T", " ").replace("Z", "")} UTC`;
}

/** Gruppe „Zeitstempel“ im Bereich „Nachweis“. */
export function TimestampsGroup({ review }: { review: ReviewDetail }) {
  const [status, setStatus] = useState<TimestampsStatus | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [open, setOpen] = useState("");

  useEffect(() => {
    api.timestamps(review.id).then(setStatus).catch((e) => setError(errorText(e)));
  }, [review.id]);

  if (!status) return error ? <Banner kind="error">{error}</Banner> : null;

  async function stampNow() {
    setBusy(true);
    setError("");
    try {
      setStatus(await api.timestampNow(review.id));
    } catch (e) {
      setError(errorText(e));
    }
    setBusy(false);
  }

  async function saveToken(id: string, time: string) {
    const name = `zeitstempel-${time.replace(/\D/g, "").slice(0, 14)}.tst`;
    const path = await save({ defaultPath: await inFolder("export", name, review.id), filters: [{ name: t("Zeitstempel"), extensions: ["tst"] }] });
    if (path) await api.exportTimestamp(review.id, id, path).catch((e) => setError(errorText(e)));
  }

  const open_milestones = status.milestones.filter((m) => !m.stamped);
  const last = status.stamps[status.stamps.length - 1];

  return (
    <>
      <Group
        title={t("Zeitstempel")}
        footer={t("Die Signaturen im Log belegen, wer etwas entschieden hat; die Zeitangaben stammen von den Rechnern des Teams. Ein Zeitstempeldienst nach RFC 3161 bestätigt von außen, dass der Stand des Logs zu einem Zeitpunkt vorlag. An den Dienst geht nur ein Hash.")}
        more={t("Geprüft wird die Signatur des Dienstes, nicht, ob sein Zertifikat zu einer vertrauenswürdigen Stelle führt; dafür lässt sich jeder Zeitstempel speichern und mit „openssl ts -verify“ gegen das Wurzelzertifikat des Dienstes prüfen.")}
        action={status.can_stamp && status.service ? (busy ? <Working>{t("Stempelt …")}</Working> : <button className="small primary" disabled={busy} onClick={stampNow}><Icon name="shield" size={13} /> {t("Jetzt stempeln")}</button>) : undefined}
      >
        <Row>
          <span className="sync-line">
            {status.service
              ? t("Dienst auf diesem Rechner: {service}.", { service: status.service })
              : status.can_stamp
                ? t("Kein Zeitstempeldienst eingetragen. Die Adresse steht in den Einstellungen des Programms.")
                : t("Zeitstempel holt die Leitung.")}
            <small>
              {status.service && status.can_stamp && (status.auto
                ? t("Die App stempelt von selbst nach der Registrierung, nach dem Abschluss einer Stufe mit Gate und vor einem Reproduktionspaket.")
                : t("Für dieses Review ist das selbsttätige Stempeln abgestellt."))}
              {last && <> {tn("{n} Ereignis seit dem letzten Zeitstempel.", "{n} Ereignisse seit dem letzten Zeitstempel.", status.uncovered)}</>}
            </small>
          </span>
          {open_milestones.length > 0 && (status.service || status.stamps.length > 0)
            ? <Pill tone="yellow">{tn("{n} Meilenstein ohne Zeitstempel", "{n} Meilensteine ohne Zeitstempel", open_milestones.length)}</Pill>
            : last ? <Pill tone="green">{t("Meilensteine belegt")}</Pill> : null}
        </Row>
        {status.failed && <Row><span className="error-text">{t("Der letzte Versuch, von selbst zu stempeln, ist gescheitert: {reason}", { reason: status.failed })}</span></Row>}
        {status.stamps.map((s) => (
          <Row key={s.id}>
            <span className="sync-line">
              <span><code>{utc(s.time)}</code>, {s.tsa}{" "}{s.valid ? <Pill tone="green">{t("passt zum Log")}</Pill> : <Pill tone="red">{t("stimmt nicht")}</Pill>}</span>
              <small>
                {tn("{n} Ereignis", "{n} Ereignisse", s.n_events)}, {tn("{n} Kette", "{n} Ketten", s.n_chains)}
                {s.n_unchecked > 0 && <>, {tn("{n} Kette fehlt in dieser Datei und ist nicht nachgerechnet", "{n} Ketten fehlen in dieser Datei und sind nicht nachgerechnet", s.n_unchecked)}</>}
                {s.covers.length > 0 && <>, {t("belegt: {what}", { what: s.covers.join(", ") })}</>}
              </small>
              {!s.valid && <small className="error-text">{s.problem}</small>}
              {open === s.id && (
                <small className="stamp-details">
                  {t("SHA-256 des Stands")}: <code>{s.heads_sha256}</code><br />
                  {s.signer && <>{t("Zertifikat")}: {s.signer.subject}<br />{t("Aussteller")}: {s.signer.issuer}<br />{t("Fingerabdruck des Zertifikats")}: <code>{s.signer.fingerprint}</code><br /></>}
                  {t("Seriennummer beim Dienst")}: <code>{s.serial}</code>
                </small>
              )}
            </span>
            <span className="inline-actions">
              <button className="small" onClick={() => setOpen(open === s.id ? "" : s.id)}>{open === s.id ? t("Weniger") : t("Einzelheiten")}</button>
              <button className="small" onClick={() => saveToken(s.id, s.time)}>{t("Speichern …")}</button>
            </span>
          </Row>
        ))}
        {(status.service || status.stamps.length > 0) && open_milestones.map((m) => (
          <Row key={`${m.kind}-${m.at}`}>
            <span className="sync-line">{m.label}<small>{t("Noch ohne Zeitstempel.")}</small></span>
          </Row>
        ))}
        {status.stamps.length === 0 && status.service && open_milestones.length === 0 && (
          <Row><span className="muted">{t("Noch kein Zeitstempel. Der erste entsteht nach der Registrierung, nach dem Abschluss einer Stufe mit Gate oder per Knopf.")}</span></Row>
        )}
      </Group>
      {error && <Banner kind="error">{error}</Banner>}
    </>
  );
}
