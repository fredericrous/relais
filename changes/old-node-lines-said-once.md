A `programme drive` run by hand now says each `lease lost` notice and each
`report of <session> refused: …` line once, not on every pass. A drive you run by
hand still shows, once, a line the tick already printed (except the `lease lost`
notice of a session already fenced: stopped, ended, or not yours to signal), and
the tick does not repeat a line your drive showed. A stop that will be tried
again (the signal or the fence marker failed) is reported once; a later success
is still reported. The report is refused on every pass as before.
