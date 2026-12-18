//! The two word lists a ticket id is drawn from: `<adjective>-<noun>`, such
//! as `amber-otter` (docs/plans/2026-12-18-ticket-id-allocator.md, Words).
//!
//! The lists only grow: an id already recorded in a forge ref must stay
//! parseable, so a word is never removed or renamed.

pub const ADJECTIVES: &[&str] = &[
    "amber", "azure", "bold", "brave", "brief", "bright", "broad", "brisk", "calm", "clean",
    "clear", "clever", "close", "cold", "cool", "crisp", "curly", "daily", "dainty", "damp",
    "dark", "deep", "dense", "dry", "dusty", "eager", "early", "easy", "empty", "even", "fair",
    "fancy", "fast", "firm", "fit", "flat", "fond", "free", "fresh", "full", "gentle", "glad",
    "gold", "good", "grand", "great", "green", "grey", "grim", "happy", "hard", "hasty", "hazy",
    "high", "honest", "huge", "humble", "icy", "ideal", "inner", "iron", "jolly", "keen", "kind",
    "large", "late", "lazy", "lean", "light", "lone", "long", "loud", "loyal", "lucky", "main",
    "major", "mellow", "merry", "mild", "minor", "misty", "modest", "moist", "neat", "nice",
    "noble", "odd", "old", "open", "pale", "plain", "plump", "polite", "proud", "pure", "quick",
    "quiet", "rapid", "rare", "raw", "ready", "real", "rich", "ripe", "rough", "round", "royal",
    "rural", "safe", "sandy", "sharp", "shiny", "short", "shy", "silent", "silky", "silver",
    "simple", "sleek", "slim", "slow", "small", "smart", "smooth", "snowy", "soft", "solid",
    "sour", "spare", "steady", "steep", "stern", "still", "stout", "sturdy", "sunny", "super",
    "sweet", "swift", "tall", "tame", "tart", "tender", "thick", "thin", "tidy", "tiny", "tough",
    "true", "vast", "vivid", "warm", "wavy", "weary", "wet", "wide", "wild", "windy", "wise",
    "witty", "young", "zesty", "acid", "agile", "airy", "alert", "alpine", "ample", "apt",
    "arctic", "ardent", "argent", "ashen", "avid", "balmy", "bare", "beige", "blithe", "blond",
    "blue", "blunt", "bony", "brazen", "breezy", "brown", "bubbly", "burly", "busy", "candid",
    "casual", "chilly", "civic", "cobalt", "comfy", "coral", "cosmic", "cozy", "crafty", "cubic",
    "cuddly", "curved", "cyan", "dapper", "dear", "decent", "dewy", "direct", "divine", "dizzy",
    "docile", "dreamy", "dual", "earthy", "ebony", "elfin", "elite", "epic", "equal", "exact",
    "exotic", "fabled", "faint", "fallow", "famed", "fiery", "fine", "fixed", "fluffy", "foamy",
    "frosty", "frozen", "fuzzy", "giant", "gifted", "glassy", "glossy", "golden", "grassy",
    "gritty", "groovy", "grown", "hardy", "hearty", "heavy", "hidden", "hilly", "holy", "homey",
    "humid", "hushy", "indigo", "ivory", "jade", "jaunty", "jazzy", "joyful", "jumbo", "just",
    "kindly", "knotty", "lacy", "lanky", "leafy", "legal", "lemon", "level", "lilac", "limber",
    "linen", "lively", "lofty", "lunar", "lush", "magic", "maple", "marine", "mauve", "meek",
    "mighty", "mint", "minty", "modern", "mossy", "muddy", "murky", "mystic", "narrow", "native",
    "navy", "nifty", "nimble", "nippy", "normal", "novel", "nutty", "oaken", "oval", "pastel",
    "peachy", "pearly", "peppy", "perky", "petite", "pine", "pink", "placid", "plush", "polar",
    "prime", "prized", "proper", "prompt", "quaint", "quirky", "regal", "remote", "rosy", "rowdy",
    "ruby", "rugged", "rustic", "sable", "sage", "salty", "satin", "savvy", "scenic", "secure",
    "serene", "shady", "sheer", "shrewd", "sleepy", "snug", "social", "solar", "sonic", "spicy",
    "spiffy", "spry", "square", "stable", "starry", "stark", "stormy", "subtle", "sudden",
    "sugary", "sunlit", "supple", "sure", "svelte", "tawny", "teal", "tepid", "timely", "topaz",
    "trusty", "ultra", "umber", "unique", "upbeat", "urban", "useful", "valid", "velvet", "verbal",
    "violet", "viral", "vital", "wary", "wintry", "wooden", "woolly", "worthy", "yellow", "zany",
    "zen", "bouncy", "brainy", "bronze", "cheery", "chief", "chunky", "comic", "creamy", "dandy",
    "daring", "eerie", "elated", "feisty", "fluent", "forest", "frank", "frugal", "genial",
    "gleamy", "gutsy", "handy", "heroic", "hollow", "homely", "idle", "inland", "jovial", "lavish",
    "lucid", "lyric", "mental", "mirthy", "mobile", "molten", "mutual", "nomad", "nutmeg",
    "obtuse", "ochre", "olive", "onyx", "orange", "ornate", "patchy", "plucky", "poised", "pointy",
    "portly", "potent", "pretty", "primal", "rainy", "rapt", "russet", "sacred", "shaggy",
    "sienna", "smoky", "snappy", "sober", "sparse", "speedy", "spotty", "steely", "stocky",
    "sylvan", "tangy", "tasty", "thorny", "tonal", "trim", "tropic", "twin", "unbent", "unseen",
    "upper", "utter", "vacant", "vernal", "vocal", "winged", "wired", "woven", "wry", "yearly",
    "zigzag", "adept", "avian", "deft", "devout", "dulcet", "fleet", "floral", "gamy", "gaunt",
    "glib", "gnarly", "hale", "humane", "inked", "jocund", "lithe", "modal", "oaten", "ornery",
    "pliant", "plumed", "rested", "roomy", "ruddy", "sedate", "sinewy", "spunky", "stoic", "tidal",
    "turbid", "wiry", "brawny", "cedar", "chalky", "dotted", "feline",
];

pub const NOUNS: &[&str] = &[
    "acorn", "anchor", "angel", "ant", "apple", "arch", "arrow", "aspen", "atlas", "axe", "badger",
    "bakery", "bamboo", "banjo", "barn", "basin", "basket", "bat", "beach", "beacon", "bear",
    "beaver", "bee", "beetle", "bell", "berry", "birch", "bird", "bison", "bolt", "bone", "book",
    "boot", "bottle", "bow", "bowl", "branch", "bread", "brick", "bridge", "brook", "broom",
    "brush", "bucket", "bud", "bull", "cabin", "cable", "cactus", "cake", "camel", "camp",
    "candle", "canoe", "canyon", "cape", "card", "cart", "castle", "cat", "cave", "chair", "chalk",
    "charm", "cheese", "cherry", "chess", "chick", "cider", "circle", "cliff", "clock", "cloud",
    "clover", "coast", "cobra", "comet", "cork", "cove", "crab", "crane", "creek", "crow", "crown",
    "cub", "daisy", "dawn", "deer", "delta", "desert", "dew", "dingo", "dock", "dog", "dome",
    "donkey", "door", "dove", "dragon", "drum", "duck", "dune", "eagle", "echo", "eel", "elk",
    "elm", "ember", "engine", "fable", "falcon", "farm", "fern", "ferry", "field", "finch", "fire",
    "fish", "flame", "flask", "flint", "flower", "fog", "fork", "fort", "fox", "frog", "frost",
    "garden", "gate", "gecko", "gem", "geyser", "globe", "glove", "goat", "goose", "gorge",
    "grape", "grass", "grove", "gull", "hammer", "harbor", "hare", "hawk", "hazel", "heron",
    "hill", "hive", "horse", "hound", "house", "ibis", "igloo", "inlet", "iris", "island", "ivy",
    "jacket", "jaguar", "jar", "jay", "jelly", "jewel", "kayak", "kelp", "kettle", "key", "kite",
    "kiwi", "knoll", "koala", "ladder", "lagoon", "lake", "lamp", "lark", "lava", "leaf", "lily",
    "lion", "lizard", "llama", "lotus", "lynx", "magnet", "mango", "marsh", "meadow", "melon",
    "mesa", "mink", "mole", "moon", "moose", "moss", "moth", "mouse", "mule", "nest", "newt",
    "night", "oak", "oasis", "ocean", "onion", "orbit", "orchid", "otter", "owl", "oyster",
    "paddle", "palm", "panda", "parrot", "path", "peach", "pear", "pebble", "pepper", "pier",
    "plains", "planet", "plum", "pond", "pony", "poppy", "puffin", "puma", "quail", "quartz",
    "quill", "rabbit", "raven", "reef", "ridge", "river", "robin", "rocket", "root", "rose",
    "sail", "salmon", "sand", "seal", "shell", "shore", "sloth", "snail", "spruce", "squid",
    "stag", "star", "stork", "stream", "swan", "tiger", "trout", "tulip", "turtle", "valley",
    "walrus", "willow", "wolf", "wren", "yak", "zebra", "anvil", "apron", "armor", "bagel",
    "barrel", "bench", "blade", "bonnet", "bridle", "buckle", "button", "camera", "candy",
    "canvas", "carpet", "cellar", "chapel", "cinder", "clay", "cloak", "clam", "cobble", "cocoa",
    "comb", "copper", "cotton", "cradle", "crate", "crayon", "crypt", "cup", "cymbal", "dagger",
    "denim", "dish", "drawer", "dusk", "elder", "fabric", "fiddle", "fig", "flute", "foal",
    "forge", "gadget", "garlic", "ginger", "glider", "goblet", "gravel", "guitar", "harp",
    "hearth", "helmet", "hermit", "hinge", "honey", "hoop", "ink", "jester", "jungle", "kernel",
    "kitten", "knight", "lace", "ledge", "lens", "lime", "locket", "lodge", "loom", "lumber",
    "lute", "magpie", "mallet", "mantle", "marble", "marmot", "mason", "mirror", "mitten", "monk",
    "mortar", "mural", "muffin", "nectar", "needle", "nettle", "noodle", "nugget", "oar", "oven",
    "pagoda", "palace", "pantry", "parlor", "patch", "pearl", "pencil", "piano", "pillar",
    "pillow", "pirate", "pixie", "plaza", "plow", "pocket", "poet", "porch", "potter", "prism",
    "puzzle", "quiver", "radish", "raft", "rain", "ranch", "rattle", "ribbon", "rudder", "saddle",
    "sandal", "scarf", "scroll", "shadow", "shield", "shovel", "signal", "silo", "skiff", "slate",
    "sled", "sonnet", "spoon", "spring", "statue", "stone", "stove", "sword", "tavern", "teapot",
    "tent", "thorn", "ticket", "timber", "toad", "tomato", "torch", "tower", "trail", "tree",
    "tundra", "tunnel", "turnip", "vessel", "vine", "violin", "voyage", "wagon", "walnut", "wasp",
    "waves", "weasel", "wheat", "wheel", "whale", "wigwam", "window", "wizard", "wool", "yarn",
    "zephyr", "abbey", "alder", "almond", "amulet", "arbor", "ark", "bale", "barley", "basil",
    "bay", "bayou", "beam", "bean", "belfry", "bishop", "bluff", "bobcat", "bough", "breeze",
    "briar", "brine", "bugle", "bunny", "burrow", "bush", "butter", "cairn", "caper", "carrot",
    "chime", "cicada", "clove", "cocoon", "condor", "cougar", "coyote", "cuckoo", "dahlia", "dory",
    "ermine", "fawn", "fennel", "ferret", "fiord", "fjord", "flax", "flock", "flurry", "fudge",
    "gander", "garnet", "gannet", "gazebo", "glen", "goblin", "gopher", "gourd", "grotto",
    "grouse", "guava",
];

/// The two words of a word id: the stem's first two `-` segments, when the
/// first is an adjective and the second a noun. A legacy stem such as
/// `f217-foo` is never a word id.
pub fn word_pair(stem: &str) -> Option<(&'static str, &'static str)> {
    let mut segments = stem.split('-');
    let adjective = segments.next()?;
    let noun = segments.next()?;
    let adjective = ADJECTIVES.iter().find(|word| **word == adjective)?;
    let noun = NOUNS.iter().find(|word| **word == noun)?;
    Some((adjective, noun))
}

/// Whether `stem` starts with a word pair.
pub fn is_word_id(stem: &str) -> bool {
    word_pair(stem).is_some()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn well_formed(list: &[&str]) {
        assert!(list.len() >= 500, "{} words", list.len());
        let mut seen = BTreeSet::new();
        for word in list {
            assert!(
                (3..=6).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_lowercase()),
                "{word} is not 3 to 6 lowercase letters"
            );
            assert!(seen.insert(*word), "{word} is listed twice");
        }
    }

    #[test]
    fn the_lists_hold_about_five_hundred_clean_words_each() {
        well_formed(ADJECTIVES);
        well_formed(NOUNS);
    }

    #[test]
    fn a_pair_of_listed_words_is_a_word_id_in_either_stem_form() {
        assert_eq!(word_pair("amber-otter"), Some(("amber", "otter")));
        assert_eq!(
            word_pair("amber-otter-fix-the-thing"),
            Some(("amber", "otter"))
        );
        assert!(is_word_id("amber-otter"));
    }

    #[test]
    fn a_legacy_stem_is_never_a_word_id() {
        for stem in [
            "f217-foo",
            "t45-a-b",
            "f95",
            "a1-b2",
            "otter-amber",
            "custom-ticket",
        ] {
            assert!(!is_word_id(stem), "{stem}");
        }
    }
}
