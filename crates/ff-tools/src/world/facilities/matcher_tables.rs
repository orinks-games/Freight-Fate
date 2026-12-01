//! The word lists and `industrial=*` value sets the matcher reads. Every name
//! pattern is a whole-word alternation over an object's lowercased name,
//! operator and brand, so "steel" matches and "Steele" does not.
//!
//! The French words and Canadian names (2026-12-01) each came from a real
//! object the Canadian run left unmatched; `matcher.rs` tests name one per
//! word. French that would sweep in the wrong places was left out: a
//! "carrière" in the extract is a street name, and a "brasserie" is a pub.

use std::sync::LazyLock;

use regex::Regex;

pub const WAREHOUSE_TYPES: &[&str] = &[
    "dry_warehouse",
    "warehouse",
    "distribution",
    "cross_dock",
    "terminal",
    "company_yard",
];
pub const MANUFACTURING_TYPES: &[&str] = &["manufacturing", "manufacturing_plant"];
pub const RETAIL_DC_TYPES: &[&str] = &["grocery_retail_dc", "retail_distribution"];

pub const WAREHOUSE_INDUSTRIAL: &[&str] = &[
    "logistics",
    "warehouse",
    "warehousing",
    "distribution",
    "distributor",
    "trucking",
];
pub const MANUFACTURING_INDUSTRIAL: &[&str] = &["factory", "manufacturing", "manufacture"];
pub const COLD_INDUSTRIAL: &[&str] = &["refrigerated_warehouse", "cold_storage"];
pub const FOOD_INDUSTRIAL: &[&str] = &[
    "food",
    "food_processing",
    "food_industry",
    "bakery",
    "dairy",
    "slaughterhouse",
    "poultry_processing",
    "meat_processing",
    "meat",
    "soft_drinks",
    "beverages",
    "sugar",
    "rice_mill",
    "confectionery",
];
pub const NOT_AUTOMOTIVE_INDUSTRIAL: &[&str] = &["scrap_yard", "auto_wrecker"];
pub const ELEVATOR_INDUSTRIAL: &[&str] = &[
    "grain",
    "grain_elevator",
    "agriculture",
    "agricultural",
    "feed",
    "flour_mill",
    "silo",
];
pub const QUARRY_INDUSTRIAL: &[&str] = &[
    "mine",
    "mining",
    "quarry",
    "gravel_pit",
    "sand_pit",
    "aggregate",
    "cement",
];
pub const MATERIALS_INDUSTRIAL: &[&str] = &[
    "concrete_plant",
    "concrete",
    "asphalt_plant",
    "asphalt",
    "brickyard",
    "cement",
    "building_materials",
    "aggregate",
];
pub const FOREST_INDUSTRIAL: &[&str] = &[
    "sawmill",
    "wood",
    "wood_processing",
    "timber",
    "lumber",
    "paper_mill",
    "papermill",
    "paper",
    "pulp_mill",
    "furniture",
];

fn words(pattern: &str) -> Regex {
    Regex::new(&format!(r"\b(?:{pattern})\b")).expect("fixed pattern")
}

macro_rules! name_words {
    ($($name:ident = $pattern:expr;)*) => {
        $(pub static $name: LazyLock<Regex> = LazyLock::new(|| words($pattern));)*
    };
}

name_words! {
    WAREHOUSE_NAME = concat!(
        r"logistics|freight|warehouses?|warehousing|distribution|distributing|distributors?|",
        r"cross[- ]?dock|trucking|cartage|truck (?:terminal|lines?)|motor (?:freight|lines?)|",
        r"freight (?:terminal|lines?)|supply chain|transfer (?:&|and) storage|",
        // A Canadian carrier is "Manitoulin Transport"; Quebec's warehouse is
        // an entrepôt, and Sobeys calls its distribution centre a retail
        // support centre.
        r"transports?|camionnage|entrep[oô]ts?|entreposage|retail support cent(?:er|re)"
    );
    SELF_STORAGE_NAME = concat!(
        r"self[- ]storage|mini[- ]storage|storage units?|public storage|u-haul|uhaul|extra space|",
        r"rv storage|boat storage"
    );
    MANUFACTURING_NAME = concat!(
        r"manufacturing|manufacturers?|mfg|factory|plant|works|mills?|foundry|fabrication|",
        r"fabricators?|fabricating|industries|machining|machine (?:shop|works|company|co)|",
        r"plastics|packaging|castings?|forge|forgings?|assembly plant|tool (?:&|and) die|",
        r"usines?|fonderie|aluminerie|aci[eé]rie"
    );
    UTILITY_NAME = concat!(
        r"wastewater|sewage|sewer|septic|water|treatment|pump(?:ing)? station|substation|power|",
        r"generating|landfill|transfer station|recycling|salvage|towing|compressor station|",
        r"heating|chilling|chiller|cooling|steam|boiler|physical plant|central plant|utilities|",
        r"former|formerly|abandoned|vacant|defunct|demolished|",
        // A works or warehouse turned to another use keeps its building tag.
        r"lofts?|apartments?|condos?|condominiums?|museum|gallery|theat(?:er|re)|studios?|church|",
        r"ministries|temple|brewery|brewing|winery|distillery|cemetery|gym|fitness|club|",
        r"schools?|university|college|academy|institute|hotel|restaurant|library|",
        // Behind a gate no carrier drives through unannounced, or a pipeline yard.
        r"army|navy|naval|air force|afb|national guard|coast guard|squadron|military|",
        r"marine corps|armory|ammunition|base supply|pipeline|gas|",
        // Quebec's water works are an "usine" too, and "ancienne" is former.
        r"eau potable|eaux|[eé]puration|usine de filtration|ancien(?:ne)?s?|d[eé]saffect[eé]e?s?"
    );
    CIVIC_NAME = concat!(
        r"fire|police|sheriff|county|city of|town of|village of|township|district|department|",
        r"public works|maintenance|fleet|garage|transit|bus|airport|airline|hangar|aviation|arts?|",
        r"hospital|clinic|medical|jail|prison|correctional|animal|humane|caltrans|dot|highway|",
        r"road (?:&|and) bridge|parks?|body shop|auto body|collision|repair|tires?|car wash|",
        r"post office|cbp|customs|border patrol|port of entry|federal|municipal|authority|",
        r"traffic|housing|",
        // The province's road depots, the city's bus garages and a base's
        // transport section all carry the carrier's word, "transport".
        r"minist[eè]re|gouvernement|ville de|municipalit[eé]|voirie|travaux publics|stm|",
        r"centre de transport|r[eé]seau de transport|transports? qu[eé]bec|training|",
        r"soci[eé]t[eé] de transport|centre administratif|",
        r"\d+ wing|rceme"
    );
    INDUSTRIAL_PARK_NAME = concat!(
        r"(?:industrial|business|commerce|logistics|distribution|trade) ",
        r"(?:park|center|centre|district|complex|campus)|",
        r"parc industriel|zone industrielle"
    );
    INTERMODAL_TRADE_NAME =
        r"intermodal|transload(?:ing)?|rail ?port|logistics park|container (?:yard|terminal)";
    RAIL_YARD_NAME = r"yard|ramp|terminal";
    // `via rail` is Canada's passenger railway: the operator tag reads "VIA Rail"
    // on its maintenance centre (way/35193873), and the phrase is narrow enough
    // to leave a freight name that merely contains the word "via" alone.
    PASSENGER_RAIL_NAME = concat!(
        r"via rail|amtrak|metro|metrolink|metra|transit|light rail|commuter|subway|streetcar|trolley|",
        r"passenger|museum|bart|marta|septa|mbta|njt|lirr|caltrain|sounder|trax|dart|max|",
        r"tourist|scenic|heritage|historic|zoo|miniature|maintenance facility|coach|",
        // Vancouver's commuter train and Ottawa's transit agency: a layover
        // yard and a light-rail shop had each been taken for a freight ramp.
        r"west coast express|oc transpo"
    );
    PORT_NAME = concat!(
        r"port of|seaport|port authority|river ?port|",
        r"(?:marine|container|cargo|bulk|shipping|port|ocean|maritime) terminal"
    );
    NOT_PORT_NAME = concat!(
        r"marina|yacht|cruise|ferry|ferries|landing|boat|boats|fishing|sailing|rowing|museum|",
        r"restaurant|aquarium"
    );
    COLD_NAME =
        r"cold storage|refrigerated|refrigeration|freezers?|frozen|cold chain|americold|lineage";
    FOOD_NAME = concat!(
        r"foods?|meats?|packing|packers|poultry|dairy|dairies|creamery|bakery|bakeries|baking|",
        r"beef|pork|cannery|canning|flour|sugar|beverages?|bottling|bottlers|snacks?|frozen|",
        r"cheese|milk|produce|seafoods?|eggs?|tortillas?|potato(?:es)?|rice|",
        r"aliments?|alimentaires?|viandes?|volailles?|laiterie|fromagerie|boulangerie|abattoirs?"
    );
    FOOD_PRODUCT = concat!(
        r"food|foods|meat|poultry|dairy|milk|cheese|bread|flour|sugar|beverages?|soft_drinks|",
        r"snacks?|eggs?|frozen_food|pet_food"
    );
    GROCER_NAME = concat!(
        r"grocery|groceries|grocers?|foods?|supermarkets?|walmart|wal-mart|sam's club|kroger|",
        r"target|costco|safeway|albertsons|publix|meijer|aldi|h-e-b|heb|sysco|us foods|",
        r"dollar general|dollar tree|family dollar|winco|hy-vee|wegmans|food lion|giant eagle|",
        r"shoprite|stop (?:&|and) shop|walgreens|cvs|lowe's|home depot|menards|kohl's|",
        r"tractor supply|big lots|ross|tj maxx|tjx|macy's|best buy|ace hardware|",
        r"associated (?:wholesale )?grocers|supervalu|unfi|c&s wholesale|spartannash|mclane|",
        r"gordon food service|performance food|core-mark|trader joe's|whole foods|save mart|",
        r"raley's|food 4 less|smart & final|winn-dixie|piggly wiggly|ingles|harris teeter|",
        r"hannaford|price chopper|fareway|schnucks|dierbergs|brookshire|united supermarkets|",
        r"canadian tire|sobeys|loblaws?"
    );
    FOOD_TERMINAL_NAME = r"produce|food|foods|farmers";
    FOOD_TERMINAL_KIND = r"terminal|market|distribution";
    PARCEL_NAME = concat!(
        r"ups|fedex|dhl|usps|postal|parcel|packages?|sortation|sort (?:center|facility)|",
        r"fulfillment|amazon|ontrac|lasership|purolator|",
        r"canada post|postes canada|traitement du courrier|canpar"
    );
    // A parcel counter is not a hub, whatever amenity it was given.
    NOT_PARCEL_NAME = r"store|fedex office|mailbox(?:es)?|pak ?mail|postnet|lockers?|drop ?box";
    AIR_CARGO_NAME = r"air cargo|cargo|air ?freight";
    BUSINESS_NAME = concat!(
        r"inc|incorporated|llc|ltd|co|company|companies|corp|corporation|industries|industrial|",
        r"products|supply|systems|technologies|international|enterprises|group|usa|america|",
        r"holdings|solutions|materials|equipment|components|controls"
    );
    NOT_ASSUMED_NAME = concat!(
        r"construction|contractors?|contracting|builders?|paving|excavating|excavation|roofing|",
        r"plumbing|landscap\w*|nursery|farms?|ranch|realty|properties|storage|rentals?|",
        r"parque|s\.?a\.? de c\.?v\.?"
    );
    // Grain elevators. "Elevator" alone is a lift company, so the bare word only
    // counts beside a farm word; grain, co-op and agronomy stand on their own.
    ELEVATOR_NAME = concat!(
        r"grains?|silos?|agronomy|agri\w*|soybeans?|wheat|milo|sorghum|",
        r"(?:farmers|country|co-?op|cooperative|grain)(?: \w+)? elevators?|",
        r"co-?op|cooperative|feed (?:mill|and grain)|seed (?:company|co|house)|",
        r"elevator (?:company|co|inc|llc)|meunerie"
    );
    NOT_ELEVATOR_NAME = concat!(
        r"otis|schindler|thyssen\w*|kone|escalators?|",
        r"elevator (?:inspection|repair|service|maintenance|consultants?)|",
        r"credit union|food co-?op|grocery|market"
    );
    // Quarries and mines. Bare "pit" and "mine" are a barbecue and a street name.
    QUARRY_NAME = concat!(
        r"quarry|quarries|mining|aggregates?|crushed stone|",
        r"(?:sand|gravel|rock|stone|borrow)(?: (?:&|and) \w+)? pit|sand (?:&|and) gravel|",
        r"limestone|granite|basalt|dolomite|marble|gypsum|",
        r"(?:coal|copper|iron|gold|salt|potash) mine"
    );
    // Construction materials: the ready-mix plant, the asphalt plant, the
    // aggregate yard a dump truck is loaded at.
    MATERIALS_NAME = concat!(
        r"concrete|ready[- ]?mix|redi[- ]?mix|asphalt|aggregates?|cement|masonry|",
        r"brick (?:&|and) block|brickyard|block (?:plant|company|co)|precast|",
        r"building (?:materials|supply|products)|builders (?:supply|warehouse)|",
        r"sand (?:&|and) gravel|crushed stone|quarry|b[eé]ton|asphalte|ciment"
    );
    // Lumber and paper. "Paper" alone is a stationer and "mill" a Miller.
    FOREST_NAME = concat!(
        r"lumber|sawmills?|saw mills?|timber|hardwoods?|softwoods?|plywood|veneer|pulp|",
        r"paper ?(?:mill|board|products|company|co)|containerboard|corrugated|",
        r"wood (?:products|preserving|treating)|forest products|millwork|particle ?board|",
        r"cellulose|pallets?|logging|scieries?|produits forestiers|papiers"
    );
}
