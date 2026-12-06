{{/* SPDX-License-Identifier: MPL-2.0 */}}
{{/* The chart's names, labels (the objects' with the version, the pod's without) and its refusals: an image by tag, a
   gateway with no origin, a log folder too small for its guard, a stop whose grace does not hold its pause and the
   gateway's drain. */}}

{{- define "ngfxe-gateway.labels" -}}
app.kubernetes.io/name: ngfxe-gateway
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
helm.sh/chart: {{ printf "%s-%s" .Chart.Name .Chart.Version | replace "+" "_" | trunc 63 | trimSuffix "-" }}
ngfxe.com/env: {{ .Values.env | quote }}
{{- end }}

{{- /* the pod's own labels: no version -- a release that relabels an unchanged build (the same image, the same values,
       a new chart version) changes nothing the pod is made from, so nothing restarts */ -}}
{{- define "ngfxe-gateway.podLabels" -}}
{{ include "ngfxe-gateway.selector" . }}
ngfxe.com/env: {{ .Values.env | quote }}
{{- end }}

{{- define "ngfxe-gateway.selector" -}}
app.kubernetes.io/name: ngfxe-gateway
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end }}

{{- define "ngfxe-gateway.image" -}}
{{- $d := required "image.digest: the gateway's image by its digest (sha256:...)" .Values.image.digest -}}
{{- if not (regexMatch "^sha256:[0-9a-f]{64}$" $d) -}}
{{- fail (printf "image.digest %q: sha256: and 64 lower-case hexadecimal digits (a digest, never a tag)" $d) -}}
{{- end -}}
{{- printf "%s@%s" .Values.image.repository $d -}}
{{- end }}

{{- /* the log folder's size in MiB (log.sizeLimit, Mi or Gi), and the gateway's guard 56 MiB short of it */ -}}
{{- define "ngfxe-gateway.logMaxMiB" -}}
{{- $s := toString .Values.log.sizeLimit -}}
{{- $mi := 0 -}}
{{- if hasSuffix "Gi" $s -}}
{{- $mi = mul (trimSuffix "Gi" $s | int) 1024 -}}
{{- else if hasSuffix "Mi" $s -}}
{{- $mi = trimSuffix "Mi" $s | int -}}
{{- end -}}
{{- if lt (int $mi) 128 -}}
{{- fail (printf "log.sizeLimit %q: at least 128Mi, in Mi or Gi (the gateway stops writing 56 MiB short of it)" $s) -}}
{{- end -}}
{{- sub $mi 56 -}}
{{- end }}

{{- /* the stop: the grace holds the pause before SIGTERM, the gateway's drain (NGFXE_GW_DRAIN_S, 20 s unless extraEnv
       says) and 5 s more */ -}}
{{- define "ngfxe-gateway.stop" -}}
{{- $drain := int (default "20" (index .Values.extraEnv "NGFXE_GW_DRAIN_S")) -}}
{{- $need := add (int .Values.stop.preStopSeconds) $drain 5 -}}
{{- if lt (int .Values.stop.graceSeconds) (int $need) -}}
{{- fail (printf "stop.graceSeconds %v: at least %d (the pause %v, the gateway's drain %d, 5 s more)" .Values.stop.graceSeconds $need .Values.stop.preStopSeconds $drain) -}}
{{- end -}}
{{- .Values.stop.graceSeconds -}}
{{- end }}

{{- define "ngfxe-gateway.origin" -}}
{{- required "origin: the app's one origin (https://... for a hosted gateway)" .Values.origin -}}
{{- end }}

{{- /* the configuration itself, which the pod's checksum is of: no label, so a new chart version alone rolls nothing */ -}}
{{- define "ngfxe-gateway.config" -}}
NGFXE_GW_ENV: {{ .Values.env | quote }}
NGFXE_GW_ORIGIN: {{ include "ngfxe-gateway.origin" . | quote }}
{{- if and .Values.gate.value (not .Values.gate.secretName) }}
NGFXE_GW_GATE: {{ .Values.gate.value | quote }}
{{- end }}
NGFXE_GW_BUILD: {{ .Values.image.digest | quote }}
NGFXE_GW_DAY_MIB: {{ .Values.dayMiB | quote }}
NGFXE_GW_TRUST_CF: {{ ternary "1" "0" .Values.trustCloudflare | quote }}
NGFXE_GW_LISTEN: "0.0.0.0:8080"
NGFXE_GW_ADMIN: "0.0.0.0:8081"
NGFXE_GW_METRICS_PORT: "8082"
NGFXE_GW_RELAY: {{ ternary "on" "off" .Values.relay | quote }}
NGFXE_GW_DIAG: {{ ternary "on" "off" .Values.diag | quote }}
{{- if .Values.log.enabled }}
NGFXE_GW_LOG_DIR: /log
NGFXE_GW_LOG_MAX_MIB: {{ include "ngfxe-gateway.logMaxMiB" . | quote }}
{{- end }}
{{- if .Values.abuse.enabled }}
NGFXE_GW_ABUSE_DIR: /abuse
{{- end }}
{{- range $k, $v := .Values.extraEnv }}
{{ $k }}: {{ $v | quote }}
{{- end }}
{{- end }}
