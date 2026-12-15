The typed rollback now counts a promoted research recipe's own budget stops
as not accepted, and their spend counts. Two causes are counted: the attempt
ceiling, and the work budget with a host suspend under a minute. Every other
budget stop (spend, admission, total, repair floor, work lost to a host
suspend of a minute or more) stays unknown, as does a stop with no stored
cause and every stop of a revision first trialled before the cause rule.
ADR-0006 section 3 is amended.
