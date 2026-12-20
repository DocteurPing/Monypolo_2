use uuid::Uuid;

/// Something that happened in a game.
///
/// Events are complete: replaying them in order is enough to follow every
/// balance and position, which is what the clients do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Event {
    TurnStarted {
        player: Uuid,
    },
    DiceRolled {
        player: Uuid,
        dice: (u8, u8),
    },
    Moved {
        player: Uuid,
        position: usize,
    },
    /// The player landed on or passed GO.
    GoMoneyReceived {
        player: Uuid,
        amount: u32,
    },
    /// The game now waits for the player to buy or decline.
    BuyOffered {
        player: Uuid,
        position: usize,
    },
    PropertyBought {
        player: Uuid,
        position: usize,
    },
    BuyDeclined {
        player: Uuid,
    },
    RentPaid {
        player: Uuid,
        owner: Uuid,
        amount: u32,
    },
    TaxPaid {
        player: Uuid,
        amount: u32,
    },
    SentToJail {
        player: Uuid,
    },
    FreedFromJail {
        player: Uuid,
    },
    /// The player is out. Everything they owned went to `creditor`, or back to
    /// the bank if there is none.
    WentBankrupt {
        player: Uuid,
        creditor: Option<Uuid>,
    },
    /// The player quit. Everything they owned went back to the bank.
    PlayerLeft {
        player: Uuid,
    },
    GameOver {
        winner: Uuid,
    },
}

/// Why a player's action was refused. The game is unchanged when this is returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RuleError {
    NotYourTurn,
    /// It is the player's turn, but the game is waiting for something else.
    NotNow,
    CannotAfford,
    GameOver,
}
