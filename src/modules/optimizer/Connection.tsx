import { memo, useEffect, useState } from "react";
import { Eye, EyeOff, Loader2, Timer } from "lucide-react";
import { errorText } from "../../lib/api";
import { EYEBROW, LoadError } from "../../components/ui";
import { speedApi, type ConnectionTimes, type Connection as ConnectionInfo, type HopKind, type PublicInfo } from "../../lib/speedApi";
import { LINK_WORD, linkSpeed, ms } from "./speedText";

const CARD = "rounded-xl bg-white/[0.03] px-4 py-3 inner-line";

const HOP_WORD: Record<HopKind, string> = {
  home: "Your network",
  shared: "Provider's shared range",
  internet: "Internet",
  silent: "No answer",
};

function signalWords(dbm: number): string {
  const how = dbm >= -60 ? "strong" : dbm >= -70 ? "fair" : "weak";
  return `${dbm} dBm (${how})`;
}

/**
 * PC Health → Network: what this PC knows about its connection, read from
 * Windows. The public address and the router/provider times are asked for
 * only on click and live only in this component: never stored, never logged.
 */
export default memo(function Connection() {
  const [info, setInfo] = useState<ConnectionInfo | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [pub, setPub] = useState<PublicInfo | null>(null);
  const [pubBusy, setPubBusy] = useState(false);
  const [pubErr, setPubErr] = useState<string | null>(null);
  const [times, setTimes] = useState<ConnectionTimes | null>(null);
  const [timesBusy, setTimesBusy] = useState(false);
  const [timesErr, setTimesErr] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    speedApi
      .connection()
      .then((c) => alive && setInfo(c))
      .catch((e) => alive && setErr(errorText(e)));
    return () => {
      alive = false;
    };
  }, []);

  const togglePublic = async () => {
    if (pub) {
      setPub(null);
      return;
    }
    setPubBusy(true);
    setPubErr(null);
    try {
      setPub(await speedApi.connectionPublic());
    } catch (e) {
      setPubErr(errorText(e));
    } finally {
      setPubBusy(false);
    }
  };
  const measure = async () => {
    setTimesBusy(true);
    setTimesErr(null);
    try {
      setTimes(await speedApi.connectionTimes());
    } catch (e) {
      setTimesErr(errorText(e));
    } finally {
      setTimesBusy(false);
    }
  };

  const link = info?.link ?? null;
  const rows: [string, string][] = [];
  if (info) {
    if (link) {
      rows.push(["Adapter", [link.alias, link.adapter].filter(Boolean).join(" · ") || "Unknown"]);
      const speed =
        link.downMbps != null
          ? link.upMbps != null && Math.round(link.upMbps) !== Math.round(link.downMbps)
            ? `${linkSpeed(link.downMbps)} down, ${linkSpeed(link.upMbps)} up`
            : linkSpeed(link.downMbps)
          : "speed unknown";
      rows.push(["Link", `${LINK_WORD[link.kind]}, ${speed}`]);
      if (link.kind === "wifi") {
        rows.push(["Wi-Fi signal", link.wifiSignal != null ? signalWords(link.wifiSignal) : "Unknown"]);
        rows.push(["Wi-Fi band", info.wifiBand ?? "band unknown"]);
      }
      if (link.mtu != null) rows.push(["Packet size", `${link.mtu} bytes`]);
    } else {
      rows.push(["Link", "No route to the internet right now."]);
    }
    rows.push(["Router", info.gateway ?? "Not found"]);
    rows.push(["IPv6", info.ipv6 ? "This adapter has an IPv6 address. Show your public address to see whether it works." : "No IPv6 address on this adapter."]);
  }

  return (
    <section data-find="your-connection" className="grid gap-3">
      <h2 className={`px-1 ${EYEBROW}`}>Your connection</h2>
      <p className="-mt-1 px-1 text-small text-zinc-500">Read from Windows on this PC. Nothing here goes over the internet unless you click.</p>
      {err && <LoadError what="your connection" error={err} />}

      <ol className="grid grid-cols-4 gap-1 text-center" aria-label="The path from this PC to the internet">
        {[
          { name: "This PC", sub: link ? LINK_WORD[link.kind] : "–" },
          { name: "Router", sub: times?.routerMs != null ? ms(times.routerMs) : "–" },
          { name: "Provider", sub: times?.providerMs != null ? ms(times.providerMs) : "–" },
          { name: "Internet", sub: times?.dnsMs != null ? `DNS ${ms(times.dnsMs)}` : "–" },
        ].map((h, i) => (
          <li key={h.name} className={`relative grid gap-0.5 ${CARD} !px-2`}>
            <span className="text-small text-zinc-200">{h.name}</span>
            <span className="font-mono text-cap text-zinc-400 tabular-nums">{h.sub}</span>
            {i < 3 && <span aria-hidden="true" className="absolute top-1/2 -right-1 z-10 h-px w-1 bg-zinc-600" />}
          </li>
        ))}
      </ol>

      <div className="grid gap-3 md:grid-cols-2">
        <div className={`grid content-start gap-2 ${CARD}`}>
          <span className={EYEBROW}>This PC side</span>
          {!info && !err && <span className="text-body text-zinc-400">Reading…</span>}
          {info && (
            <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-body">
              {rows.map(([k, v]) => (
                <div key={k} className="contents">
                  <dt className="text-zinc-500">{k}</dt>
                  <dd className="text-zinc-200 select-text">{v}</dd>
                </div>
              ))}
              <dt className="text-zinc-500">DNS</dt>
              <dd className="grid gap-0.5 text-zinc-200 select-text">
                {info.dns.length === 0
                  ? "None found"
                  : info.dns.map((d) => (
                      <span key={d.address}>
                        {d.address} <span className="text-zinc-400">· {d.label}</span>
                      </span>
                    ))}
              </dd>
            </dl>
          )}
        </div>

        <div className={`grid content-start gap-3 ${CARD}`}>
          <span className={EYEBROW}>Internet side</span>
          <div className="grid gap-1.5">
            <button className="btn justify-self-start !py-1 text-small" aria-expanded={pub != null} onClick={togglePublic} disabled={pubBusy}>
              {pubBusy ? <Loader2 size={13} className="animate-spin" /> : pub ? <EyeOff size={13} /> : <Eye size={13} />}
              {pub ? "Hide my public address" : pubBusy ? "Asking Cloudflare…" : "Show my public address"}
            </button>
            <span className="text-small text-zinc-500">Asks Cloudflare. Shown here only: FX never saves or logs it, and it's gone when you leave this page.</span>
            {pubErr && (
              <p role="alert" className="text-small text-rose-300">
                Couldn't read it: {pubErr}
              </p>
            )}
            {pub && (
              <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-body">
                <dt className="text-zinc-500">IPv4</dt>
                <dd className="text-zinc-200 select-text">{pub.ipv4 ?? "None"}</dd>
                <dt className="text-zinc-500">IPv6</dt>
                <dd className="text-zinc-200 select-text">{pub.ipv6 ?? (info?.ipv6 ? "None reached the internet" : "None")}</dd>
                {pub.provider && (
                  <>
                    <dt className="text-zinc-500">Provider</dt>
                    <dd className="text-zinc-200 select-text">
                      {pub.provider}
                      {pub.asn != null ? ` (AS${pub.asn})` : ""}
                    </dd>
                  </>
                )}
                {(pub.city || pub.country) && (
                  <>
                    <dt className="text-zinc-500">Place</dt>
                    <dd className="text-zinc-200 select-text">{[pub.city, pub.country].filter(Boolean).join(", ")}</dd>
                  </>
                )}
                {pub.site && (
                  <>
                    <dt className="text-zinc-500">Cloudflare site</dt>
                    <dd className="text-zinc-200">{pub.site}</dd>
                  </>
                )}
              </dl>
            )}
            {pub && !pub.full && <span className="text-small text-zinc-400">Only the address and country could be read this time.</span>}
          </div>

          <div className="grid gap-1.5">
            <button className="btn justify-self-start !py-1 text-small" aria-expanded={times != null} onClick={measure} disabled={timesBusy}>
              {timesBusy ? <Loader2 size={13} className="animate-spin" /> : <Timer size={13} />}
              {timesBusy ? "Measuring…" : times ? "Measure router and provider times again" : "Measure router and provider times"}
            </button>
            <span className="text-small text-zinc-500">One ping to your router and a short trace toward the internet. Takes a few seconds.</span>
            {timesErr && (
              <p role="alert" className="text-small text-rose-300">
                Couldn't measure: {timesErr}
              </p>
            )}
            {times && <Times times={times} />}
          </div>
        </div>
      </div>
    </section>
  );
});

function Times({ times }: { times: ConnectionTimes }) {
  return (
    <div className="grid gap-2 text-body">
      <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1">
        <dt className="text-zinc-500">Router</dt>
        <dd className="text-zinc-200">{times.routerMs != null ? `${ms(times.routerMs)}${times.router ? ` (${times.router})` : ""}` : "No answer"}</dd>
        <dt className="text-zinc-500">Provider</dt>
        <dd className="text-zinc-200">{times.providerMs != null ? ms(times.providerMs) : "No answer"}</dd>
        <dt className="text-zinc-500">Name lookup (DNS)</dt>
        <dd className="text-zinc-200">{times.dnsMs != null ? ms(times.dnsMs) : "Not measured"}</dd>
      </dl>
      {times.hops.length > 0 && (
        <ol className="grid gap-0.5 text-small">
          {times.hops.map((h) => (
            <li key={h.ttl} className="flex gap-3">
              <span className="w-12 text-zinc-500 tabular-nums">Hop {h.ttl}</span>
              <span className="flex-1 text-zinc-300">{HOP_WORD[h.kind]}</span>
              <span className="text-zinc-400 tabular-nums">{h.ms != null ? ms(h.ms) : "–"}</span>
            </li>
          ))}
        </ol>
      )}
      {times.cgnat && (
        <p className="text-small text-amber-200">
          Your provider shares one public address between several customers (CGNAT). Hosting a game or opening ports from home usually won't work; your provider may give you
          your own address if you ask.
        </p>
      )}
      <p className="text-small text-zinc-500">Addresses past your router aren't shown or kept.</p>
    </div>
  );
}
