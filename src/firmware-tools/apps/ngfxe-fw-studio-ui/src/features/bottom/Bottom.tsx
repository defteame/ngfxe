// SPDX-License-Identifier: MPL-2.0
// The bottom panel: the jobs (each export's progress and Cancel, then its outcome), the log's tail kept scrolled to its
// end, and every diagnostic received.

import { useEffect, useRef } from "react";
import { useStore } from "zustand";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Progress } from "@ngfxe/ui-kit/components/form";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@ngfxe/ui-kit/components/tabs";
import { count } from "../../model/format";
import { DiagnosticsTable } from "../views";
import type { Bottom as Which, StudioStore } from "../../store/store";

function Jobs({ store }: { store: StudioStore }) {
  const jobs = useStore(store, (s) => s.jobs);
  if (jobs.length === 0) {
    return <p className="text-body text-muted-foreground">No jobs.</p>;
  }
  return (
    <div className="flex flex-col gap-1.5">
      {[...jobs].reverse().map((j) => (
        <div key={j.id} className="flex items-center gap-3 text-body" data-job={j.id}>
          {j.state.kind === "running" ? (
            <>
              <Progress
                aria-label={j.label}
                className="w-40"
                value={j.total === null ? 0 : j.total === 0 ? 100 : (j.done / j.total) * 100}
              />
              <span className="font-mono text-note tabular-nums">{`${j.done} / ${j.total ?? "?"}`}</span>
              <Button
                size="sm"
                variant="outline"
                onClick={() => {
                  store.getState().send({ type: "cancel_job", id: j.id });
                }}
              >
                Cancel
              </Button>
            </>
          ) : j.state.kind === "done" ? (
            <>
              <span className="text-success">Done</span>
              <span className="text-muted-foreground">{j.state.text}</span>
            </>
          ) : j.state.kind === "failed" ? (
            <>
              <span className="text-destructive">Failed</span>
              <span className="text-destructive">{j.state.why}</span>
            </>
          ) : (
            <span className="text-warning">Cancelled</span>
          )}
          <span>{j.label}</span>
        </div>
      ))}
      {jobs.some((j) => j.state.kind !== "running") ? (
        <Button
          size="sm"
          variant="ghost"
          pull="start"
          className="self-start"
          onClick={() => {
            store.getState().send({ type: "clear_jobs" });
          }}
        >
          Clear finished
        </Button>
      ) : null}
    </div>
  );
}

function Log({ store }: { store: StudioStore }) {
  const log = useStore(store, (s) => s.log);
  const dropped = useStore(store, (s) => s.logDropped);
  const end = useRef<HTMLDivElement>(null);
  useEffect(() => {
    end.current?.scrollIntoView({ block: "end" });
  }, [log]);
  return (
    <div role="log" aria-label="Log" className="font-mono text-note">
      {dropped > 0 ? <p className="text-muted-foreground">{`… ${count(dropped, "earlier line")}`}</p> : null}
      {log.map((l, i) => (
        <p key={i}>{l}</p>
      ))}
      <div ref={end} />
    </div>
  );
}

export function Bottom({ store }: { store: StudioStore }) {
  const which = useStore(store, (s) => s.bottom);
  const running = useStore(store, (s) => s.jobs.filter((j) => j.state.kind === "running").length);
  const diags = useStore(store, (s) => s.diagnostics);
  return (
    <Tabs
      value={which}
      onValueChange={(v) => {
        store.getState().setBottom(v as Which);
      }}
      fill
    >
      <TabsList variant="line">
        <TabsTrigger value="jobs" className="tabular-nums">{`Jobs (${running} running)`}</TabsTrigger>
        <TabsTrigger value="log" className="tabular-nums">
          Log
        </TabsTrigger>
        <TabsTrigger value="diagnostics" className="tabular-nums">{`Diagnostics (${diags.length})`}</TabsTrigger>
      </TabsList>
      <TabsContent value="jobs">
        <div className="p-2">
          <Jobs store={store} />
        </div>
      </TabsContent>
      <TabsContent value="log">
        <div className="p-2">
          <Log store={store} />
        </div>
      </TabsContent>
      <TabsContent value="diagnostics">
        <div className="p-2">
          <DiagnosticsTable items={diags} />
        </div>
      </TabsContent>
    </Tabs>
  );
}
