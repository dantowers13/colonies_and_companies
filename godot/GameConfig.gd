extends Node
class_name GameConfig
## Carries choices made on the title screen across the scene change into the
## campaign. Static vars persist for the whole run, so no autoload is needed.

static var campaign_seed: int = 42
