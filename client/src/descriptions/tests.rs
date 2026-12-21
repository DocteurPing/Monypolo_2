use super::*;
use crate::test_client::Client;
use shared::protocol::CardDeck;

#[test]
fn trades_are_described_from_both_sides() {
    let client = Client::new();
    let game = client.snapshot();
    let trade = |give, take| Trade {
        id: 1,
        from: client.me,
        to: client.other,
        give,
        take,
    };
    let items = |money, tiles: &[usize], jail_cards| TradeItems {
        money,
        tiles: tiles.to_vec(),
        jail_cards,
    };
    let offered = |give, take| {
        let trade = trade(give, take);
        describe_event(&GameEvent::TradeOffered { trade }, &game)
            .unwrap()
            .0
    };
    assert_eq!(
        offered(items(100, &[], 0), items(0, &[39], 0)),
        "Me offers Other $100 for Boardwalk"
    );
    assert_eq!(
        offered(items(5, &[1, 3], 2), items(0, &[], 0)),
        "Me offers Other $5, Mediterranean Avenue, Baltic Avenue and 2 jail cards for nothing"
    );
    assert_eq!(
        offered(
            items(0, &[1, 3, 6, 8, 9], 1),
            items(0, &[11, 13, 14, 16], 0)
        ),
        "Me offers Other Mediterranean Avenue, Baltic Avenue, Oriental Avenue, 2 more tiles \
         and a jail card for St. Charles Place, States Avenue, Virginia Avenue and \
         St. James Place"
    );
}

#[test]
fn the_log_tells_what_happened() {
    let client = Client::new();
    let game = client.snapshot();
    let (player, owner) = (client.me, client.other);
    let (position, amount) = (39, 60);
    let built = |houses| GameEvent::HouseBuilt {
        player,
        position,
        houses,
        cost: 200,
    };
    let sold = |houses| GameEvent::HousesSold {
        player,
        position,
        houses,
        amount,
    };
    let trade = Trade {
        id: 1,
        from: player,
        to: owner,
        give: TradeItems::default(),
        take: TradeItems {
            money: 5,
            ..TradeItems::default()
        },
    };
    let dice = (2, 3);
    let lines = [
        (GameEvent::TurnTimedOut { player }, "Me took too long"),
        (GameEvent::DiceRolled { player, dice }, "Me rolled 2 and 3"),
        (
            GameEvent::DiceRolled {
                player,
                dice: (6, 6),
            },
            "Me rolled two 6s",
        ),
        (
            GameEvent::GoMoneyReceived { player, amount },
            "Me got $60 from GO!",
        ),
        (
            GameEvent::PropertyBought { player, position },
            "Me bought Boardwalk!",
        ),
        (
            GameEvent::BuyDeclined { player, position },
            "Me did not buy Boardwalk",
        ),
        (GameEvent::BidPlaced { player, amount }, "Me bid $60"),
        (GameEvent::AuctionPassed { player }, "Me passed"),
        (
            GameEvent::AuctionWon {
                player,
                position,
                amount,
            },
            "Me won Boardwalk for $60!",
        ),
        (
            GameEvent::AuctionFailed { position },
            "Nobody wanted Boardwalk",
        ),
        (built(4), "Me built a house on Boardwalk"),
        (built(HOTEL), "Me built a hotel on Boardwalk"),
        (sold(3), "Me sold a house on Boardwalk for $60"),
        (sold(HOTEL - 1), "Me sold a hotel on Boardwalk for $60"),
        (
            GameEvent::TileMortgaged {
                player,
                position,
                amount,
            },
            "Me mortgaged Boardwalk for $60",
        ),
        (
            GameEvent::MortgageLifted {
                player,
                position,
                cost: 66,
            },
            "Me paid back the mortgage on Boardwalk",
        ),
        (
            GameEvent::TradeDeclined {
                trade: trade.clone(),
            },
            "Other declined the trade with Me",
        ),
        (
            GameEvent::TradeWithdrawn {
                trade: trade.clone(),
            },
            "Me withdrew the offer to Other",
        ),
        (
            GameEvent::TradeDone { trade },
            "Me gave Other nothing for $5",
        ),
        (
            GameEvent::CardDrawn {
                player,
                deck: CardDeck::Chance,
                text: "Go to GO.".to_owned(),
            },
            "Me: Go to GO.",
        ),
        (GameEvent::FinePaid { player, amount }, "Me paid $60"),
        (
            GameEvent::JailCardUsed { player },
            "Me used a card to leave jail",
        ),
        (
            GameEvent::RentPaid {
                player,
                owner,
                amount,
            },
            "Me paid $60 rent to Other",
        ),
        (GameEvent::TaxPaid { player, amount }, "Me paid $60 tax"),
        (GameEvent::SentToJail { player }, "Me is going to jail!"),
        (GameEvent::FreedFromJail { player }, "Me is out of jail"),
        (
            GameEvent::WentBankrupt {
                player,
                creditor: None,
            },
            "Me is bankrupt!",
        ),
        (
            GameEvent::PlayerDisconnected { player },
            "Me lost the connection",
        ),
        (GameEvent::PlayerReconnected { player }, "Me is back"),
        (GameEvent::PlayerLeft { player }, "Me left the game"),
    ];
    for (event, line) in lines {
        let described = describe_event(&event, &game).map(|(text, _)| text);
        assert_eq!(described.as_deref(), Some(line));
    }
}

#[test]
fn the_log_leaves_out_what_is_on_screen_anyway() {
    let client = Client::new();
    let (player, to) = (client.me, client.other);
    let (position, amount) = (39, 60);
    for event in [
        GameEvent::TurnStarted { player },
        GameEvent::Moved { player, position },
        GameEvent::BuyOffered { player, position },
        GameEvent::PaymentDue {
            player,
            amount,
            creditor: None,
        },
        GameEvent::AuctionStarted { position },
        GameEvent::PrizeReceived { player, amount },
        GameEvent::GiftPaid { player, to, amount },
        GameEvent::GameOver { winner: player },
    ] {
        assert!(describe_event(&event, &client.snapshot()).is_none());
    }
}

/// Every reason the server can have. A new one has to be added here by hand.
pub(crate) const REJECTIONS: [Rejection; 37] = [
    Rejection::Malformed,
    Rejection::IncompatibleVersion,
    Rejection::InvalidName,
    Rejection::HelloExpected,
    Rejection::AlreadyIdentified,
    Rejection::InvalidPlayerCount,
    Rejection::AlreadyInQueue,
    Rejection::AlreadyInRoom,
    Rejection::AlreadyInGame,
    Rejection::NoSuchRoom,
    Rejection::RoomFull,
    Rejection::RoomStarted,
    Rejection::NotInRoom,
    Rejection::NotHost,
    Rejection::NoSuchComputer,
    Rejection::NotEnoughPlayers,
    Rejection::NotInGame,
    Rejection::NotYourTurn,
    Rejection::NotNow,
    Rejection::CannotAfford,
    Rejection::GameOver,
    Rejection::NotYours,
    Rejection::CannotBuildHere,
    Rejection::NeedsFullSet,
    Rejection::BuildEvenly,
    Rejection::NoHouses,
    Rejection::HasHouses,
    Rejection::IsMortgaged,
    Rejection::NotMortgaged,
    Rejection::NotInJail,
    Rejection::NoJailCard,
    Rejection::BidTooLow,
    Rejection::AlreadyPassed,
    Rejection::InvalidTrade,
    Rejection::TradeLeavesDebt,
    Rejection::TooManyTrades,
    Rejection::NoSuchTrade,
];

#[test]
fn every_rejection_is_explained_in_a_sentence() {
    for reason in REJECTIONS {
        let text = describe_rejection(reason);
        assert!(text.len() > 10, "{reason:?}: {text:?}");
        assert!(text.starts_with(char::is_uppercase), "{reason:?}: {text:?}");
        assert!(!text.ends_with('.'), "{reason:?}: {text:?}");
    }
}
