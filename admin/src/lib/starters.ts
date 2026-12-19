export const starters = [
  {
    "key": "articles",
    "title": "Articles",
    "subtitle": "Title, summary and story",
    "bg": "#eeeaff",
    "ink": "#6453cc",
    "fields": [
      {
        "name": "title",
        "type": "string",
        "sample": "A weekend in Kyoto"
      },
      {
        "name": "summary",
        "type": "text",
        "sample": "A two-day guide to the city."
      },
      {
        "name": "story",
        "type": "text",
        "sample": "Start with a morning walk along the river."
      }
    ]
  },
  {
    "key": "products",
    "title": "Products",
    "subtitle": "Name, price and description",
    "bg": "#dff4eb",
    "ink": "#228363",
    "fields": [
      {
        "name": "name",
        "type": "string",
        "sample": "Canvas tote"
      },
      {
        "name": "price",
        "type": "decimal",
        "sample": "24.90"
      },
      {
        "name": "description",
        "type": "text",
        "sample": "A lightweight bag for everyday use."
      }
    ]
  },
  {
    "key": "events",
    "title": "Events",
    "subtitle": "Event name, date and location",
    "bg": "#ffebdc",
    "ink": "#c55c29",
    "fields": [
      {
        "name": "event_name",
        "type": "string",
        "sample": "Summer design meetup"
      },
      {
        "name": "starts",
        "type": "timestamp",
        "sample": "2027-06-12T10:00"
      },
      {
        "name": "location",
        "type": "string",
        "sample": "Riverside Studio"
      }
    ]
  },
  {
    "key": "team_members",
    "title": "Team members",
    "subtitle": "Name, role and bio",
    "bg": "#e0efff",
    "ink": "#3973c9",
    "fields": [
      {
        "name": "name",
        "type": "string",
        "sample": "Alex Nguyen"
      },
      {
        "name": "role",
        "type": "string",
        "sample": "Designer"
      },
      {
        "name": "bio",
        "type": "text",
        "sample": "Alex designs our mobile experiences."
      }
    ]
  },
  {
    "key": "faqs",
    "title": "FAQs",
    "subtitle": "Question and answer",
    "bg": "#fbe6f0",
    "ink": "#bb467b",
    "fields": [
      {
        "name": "question",
        "type": "string",
        "sample": "How long does shipping take?"
      },
      {
        "name": "answer",
        "type": "text",
        "sample": "Usually two to four business days."
      }
    ]
  },
  {
    "key": "blank",
    "title": "Start from scratch",
    "subtitle": "Choose your own questions",
    "bg": "#edeff4",
    "ink": "#65708d",
    "fields": []
  }
] as const;
