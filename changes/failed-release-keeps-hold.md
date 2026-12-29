When a drive pass cannot give back the shared hold of an ended session, it now
keeps the hold, counts the ticket as running, prints `could not release <id>:
<why>` and tries again at the next pass. A release that changes nothing on the
ticket's row no longer extends the hold first, so failed attempts do not delay
its lapse.
