migrate-skill-count =
    { $count ->
        [one] { $count } skill
       *[other] { $count } skills
    }
