ALTER TABLE environments ADD COLUMN icon TEXT;
ALTER TABLE environments ADD COLUMN color TEXT;

WITH defaults(icon, color, aliases) AS (
    VALUES
        ('House', 'orange', '["home","house"]'),
        ('Laptop', 'blue', '["computer","pc","laptop","desk"]'),
        ('Phone', 'teal', '["phone","call","calls","mobile"]'),
        ('City', 'violet', '["town","city","errands","outside"]'),
        ('Buildings', 'slate', '["office","work"]'),
        ('ShoppingCart', 'amber', '["groceries","shop","shopping","store"]'),
        ('Car', 'rose', '["car","drive","driving"]'),
        ('Tree', 'green', '["outdoors","nature","park","garden"]'),
        ('MapPin', NULL, '["other"]')
),
-- Whitespace removed by the old JavaScript name matcher.
whitespace(chars) AS (
    SELECT char(9,10,11,12,13,32,160,5760,8192,8193,8194,8195,8196,8197,
                8198,8199,8200,8201,8202,8232,8233,8239,8287,12288,65279)
)
UPDATE environments
SET icon = defaults.icon, color = defaults.color
FROM defaults, json_each(defaults.aliases) AS alias, whitespace
WHERE lower(trim(environments.name, whitespace.chars)) = alias.value;
