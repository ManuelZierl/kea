# Recovery lease release

A concurrent fork can retain a duplicate descriptor until exec. Closing only the
worker's descriptor then leaves the next instance unable to open the store.
The rule checks for an explicit unlock; the duplicate-descriptor regression
test checks the timing and continued exclusion of other writers.
