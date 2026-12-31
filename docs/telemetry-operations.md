# Telemetry operations for 0.11

## Readiness review

On 2026-12-30 the production project was in the US with UTC reporting.
IP anonymization was on. Autocapture, automatic exceptions, console logs,
performance, Web Vitals and session recording were off. AI data processing
authorization was still enabled. Administrators can review that setting
at organization level. The connector did not expose that control.

The free plan allows 1,000,000 analytics events per billing period, with no
active subscription at inspection time. Monitor usage before rollout. No
payment, subscription, automatic reload or new budget was authorized.
The effective event retention is the plan default of 12 months. No custom
retention was set. Choose and authorize a shorter period separately, since
changing retention can permanently remove data.

The only project slot was occupied by production. No isolated project could
be created in this organization. The local tests do not prove PostHog ingestion.
Never point automated tests, local development or CI events at production.

## Future validation runs

1. Provision an independent US development project with separate ingestion
   credentials. Confirm its privacy settings and disable automatic collection.
2. Build an isolated candidate with the development project's public token
   and verified ingestion host. Use an empty OS user profile, consent only
   for this validation, then inspect, send and revoke. Verify the batch,
   event UUID deduplication, disabled profiles, GeoIP flags and weighted
   dashboards using the development project. Attach the verified receipt
   to TEL04. The one-time exception below does not extend to routine testing.
3. Configure the public ingestion token and US host as release build variables.
   Keep personal API keys out of builds. Test with telemetry disabled in CI.
4. Recheck access, AI authorization, retention, quotas and every release gate.
   Publish only after independent review and record the verified release URL.

## One-time manual validation

The maintainer authorized one manual check in the initially empty production
project using a disposable profile. The release candidate generated one
status aggregate. Direct DNS was unavailable to the isolated sender, so the
inspected batch was submitted manually through the environment proxy.
The endpoint returned HTTP 200 with a JSON status of "Ok". Consent was then
revoked and the queue cleared. The project ingestion flag changed to true.
SQL matched the event UUID, status category, one execution and version 0.11.0. Keep the
sample out of usage reporting and leave retention unchanged.
